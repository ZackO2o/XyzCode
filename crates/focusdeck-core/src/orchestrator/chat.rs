//! Permanent continuous Steward/Direct chat, L0 FS-Direct @file mentions, Diff notes & Terminal.

use super::FocusOrchestrator;
use crate::agent::{run_byok_agent, run_external_cli, ByokRequest};
use crate::compaction::{
    build_segment_handoff_header, emergency_rule_trim, evaluate_waterline, extract_rare_clue_terms,
    format_ledger_70_30_buckets, safe_work_piece_split_index, select_non_contiguous_related_turns,
    strip_repeated_boilerplate_lines, WaterlineMetrics, WaterlineZone,
    DEFAULT_EFFECTIVE_WINDOW_TOKENS,
};
use crate::companion::{CompanionAction, GeneAxis};
use crate::context_bank::{expand_hash_shortcuts, extract_habit_phrases};
use crate::git::create_hidden_checkpoint;
use crate::professions::get_profession;
use crate::tools::{
    execute_sandboxed_shell_with_env, shell::DEFAULT_SHELL_TIMEOUT_SECS, ImageAttachment,
};
use crate::types::{
    ChatMessage, ComputeProfile, ComputeSpec, DeadEndEntry, InteractionMode, LedgerEntry,
    VerbatimRecallHit, COORDINATOR_SESSION_ID,
};
use anyhow::Result;
use chrono::Utc;
use std::path::Path;
use std::sync::{atomic::Ordering, Arc};
use std::time::Instant;
use uuid::Uuid;

impl FocusOrchestrator {
    /// F3/F4: First-class Pure Rust L0 FS-Direct file reader (0 shell / 0 VM wake + path traversal guard).
    pub fn read_workspace_file_fs_direct(&self, rel_path: &str, max_chars: usize) -> Result<String, String> {
        let cwd = self.workspace_dir();
        let clean = rel_path.trim().trim_matches('"').trim_start_matches("./").trim_start_matches(".\\");
        if clean.is_empty() || clean.contains("..") {
            return Err("非法路径：禁止目录穿越 (..)".into());
        }
        if crate::hybrid_review::is_unconditional_secret_path(clean) {
            return Err(format!("安全硬围栏：禁止 `@引用` 机密凭证文件 ({})", clean));
        }
        let target = cwd.join(clean);
        let canon_root = std::fs::canonicalize(&cwd).map_err(|e| format!("工作区不可访问: {}", e))?;
        let canon_target = std::fs::canonicalize(&target).map_err(|e| format!("文件不存在: {}", e))?;
        if !canon_target.starts_with(&canon_root) {
            return Err("安全拦截：禁止读取工作区之外的文件".into());
        }
        // Re-check secret & privacy fences AFTER canonicalize so workspace symlinks -> `.env`/`secrets.vault` cannot bypass!
        let canon_rel = canon_target
            .strip_prefix(&canon_root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| clean.to_string());
        if crate::hybrid_review::is_unconditional_secret_path(&canon_rel) {
            return Err(format!("安全硬围栏：禁止通过符号链接 `@引用` 机密凭证文件 ({})", canon_rel));
        }
        if let Some(fence_err) = crate::secrets_vault::check_storage_privacy_fence(&canon_target.to_string_lossy()) {
            return Err(fence_err);
        }
        // Bounded read cap (<= 256 KB) prevents OOM spikes on huge logs, and rejects binary NUL payloads cleanly.
        use std::io::Read;
        let max_bytes = (max_chars.saturating_mul(4)).clamp(4096, 262_144) as u64;
        let mut f = std::fs::File::open(&canon_target).map_err(|e| format!("读取失败: {}", e))?;
        let mut buf = Vec::new();
        f.by_ref()
            .take(max_bytes)
            .read_to_end(&mut buf)
            .map_err(|e| format!("读取失败: {}", e))?;
        if buf.iter().take(4096).any(|&b| b == 0) {
            return Err("该文件为二进制格式，无法作为纯文本 `@引用` 注入".into());
        }
        let txt = String::from_utf8_lossy(&buf);
        self.store.record_telemetry("fs_direct", "L0 FS", 0, 0);
        Ok(txt.chars().take(max_chars).collect())
    }

    /// Expands `@path/to/file` mentions in a prompt using L0 FS-Direct zero-shell reads.
    pub fn expand_at_mentions_fs_direct(&self, text: &str) -> (String, Vec<String>) {
        let mut attached = Vec::new();
        let mut blocks = Vec::new();
        for tok in text.split_whitespace() {
            if let Some(raw) = tok.strip_prefix('@') {
                let candidate = raw.trim_end_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | ')' | ']' | '，' | '。'));
                if candidate.is_empty() || attached.contains(&candidate.to_string()) || attached.len() >= 4 {
                    continue;
                }
                if let Ok(body) = self.read_workspace_file_fs_direct(candidate, 4000) {
                    attached.push(candidate.to_string());
                    blocks.push(format!("### @{} (FS-Direct)\n```\n{}\n```", candidate, body));
                }
            }
        }
        if blocks.is_empty() {
            (text.to_string(), attached)
        } else {
            (format!("{}\n\n---\n[FS-Direct 引用文件上下文]\n{}", text, blocks.join("\n\n")), attached)
        }
    }

    /// Fast bounded workspace file list (for `@` autocomplete popup).
    pub fn list_workspace_files_flat(&self, max_files: usize) -> Vec<String> {
        let cwd = self.workspace_dir();
        let mut out = Vec::new();
        fn walk(root: &Path, dir: &Path, depth: usize, max_files: usize, out: &mut Vec<String>) {
            if depth > 4 || out.len() >= max_files {
                return;
            }
            let ignored = [".git", "target", "node_modules", "dist", ".focusdeck-worktrees"];
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                if out.len() >= max_files {
                    break;
                }
                let name = e.file_name().to_string_lossy().to_string();
                if ignored.contains(&name.as_str()) {
                    continue;
                }
                let p = e.path();
                if p.is_dir() {
                    walk(root, &p, depth + 1, max_files, out);
                } else if let Ok(rel) = p.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        walk(&cwd, &cwd, 0, max_files, &mut out);
        out
    }

    pub fn run_terminal(&self, command: &str) -> (i32, String) {
        self.run_terminal_with_spec(command, &self.default_compute_spec())
    }

    /// F3 & F4: Executes shell command according to explicit ComputeSpec and measures Attach + Handoff latency.
    pub fn run_terminal_with_spec(&self, command: &str, spec: &ComputeSpec) -> (i32, String) {
        if spec.profile == ComputeProfile::FsDirect {
            let msg = "[L0 FS-Direct 模式] 当前显式声明为仅 Workspace 状态读写（零 Shell / 零 VM 唤醒）；如需执行命令请切至 L1/L2/L3 算力档位。".to_string();
            self.store.record_telemetry("fs_direct", "fs_direct", 0, 0);
            if let Ok(mut hist) = self.terminal_history.lock() {
                hist.insert(0, (command.to_string(), msg.clone(), 0));
                hist.truncate(25);
            }
            return (0, msg);
        }

        let t0 = Instant::now();
        let g = self.store.get_guardrails();
        let effective_cmd = if spec.profile == ComputeProfile::RemoteSshGpu {
            if let Some(ref host) = spec.remote_target {
                let h = host.trim();
                if !h.is_empty() {
                    if !is_safe_ssh_host_spec(h) {
                        return (1, format!("安全拦截：非法的 SSH 目标主机格式 ({})", h));
                    }
                    let jump_flag = if let Some(j) = spec
                        .ssh_jump_host
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        if !is_safe_ssh_host_spec(j) {
                            return (1, format!("安全拦截：非法的 SSH 跳板机格式 ({})", j));
                        }
                        format!("-J {} ", j)
                    } else {
                        String::new()
                    };
                    // Single-quote escape remote payload so local shell never expands `$()` / backticks / variables
                    let safe_remote = if cfg!(target_os = "windows") {
                        format!("'{}'", command.replace('\'', "''"))
                    } else {
                        format!("'{}'", command.replace('\'', "'\\''"))
                    };
                    format!("ssh -- {}{} {}", jump_flag, h, safe_remote)
                } else {
                    command.to_string()
                }
            } else {
                command.to_string()
            }
        } else {
            command.to_string()
        };
        let attach_ms = t0.elapsed().as_millis() as u64;
        let secret_env = self
            .secrets_vault
            .lock()
            .map(|v| v.resolve_referenced_for_shell(&effective_cmd))
            .unwrap_or_default();
        // P0-3: Inject deterministic worktree port deconfliction vars as non-secret `extra_env`
        // so port numbers (`3000`/`5173`/`8080`) in terminal output are NEVER corrupted as `[REDACTED:PORT]`!
        let port_alloc = self.current_worktree_port_allocation();
        let extra_env: std::collections::HashMap<String, String> =
            port_alloc.to_env_map().into_iter().collect();
        let out = execute_sandboxed_shell_with_env(
            &self.workspace_dir(),
            &effective_cmd,
            g.enforce_high_stakes,
            DEFAULT_SHELL_TIMEOUT_SECS,
            &extra_env,
            &secret_env,
        );
        let t_handoff = Instant::now();
        let duration_ms = t0.elapsed().as_millis().max(1) as u64;
        let code = if out.ok { 0 } else { 1 };
        if let Ok(mut hist) = self.terminal_history.lock() {
            hist.insert(0, (effective_cmd.clone(), out.raw_output_for_human.clone(), code));
            hist.truncate(25);
        }
        if let Ok(mut blocks) = self.terminal_blocks.lock() {
            blocks.insert(
                0,
                super::TerminalBlock {
                    id: format!("blk_{}", &Uuid::new_v4().to_string()[..8]),
                    command: effective_cmd,
                    output: out.raw_output_for_human.clone(),
                    exit_code: code,
                    duration_ms,
                    created_at: Utc::now().format("%H:%M:%S").to_string(),
                },
            );
            blocks.truncate(30);
        }
        let handoff_ms = t_handoff.elapsed().as_millis().max(1) as u64;
        self.store.record_telemetry(
            "compute_exec",
            spec.profile.short_tag(),
            attach_ms.max(1),
            handoff_ms,
        );
        (code, out.raw_output_for_human)
    }

    /// XyzCode feature: Leave a review note on an exact changed Diff line and send straight to the agent!
    pub async fn send_diff_line_annotation(
        self: &Arc<Self>,
        file_path: &str,
        line_text: &str,
        note: &str,
    ) -> Result<ChatMessage> {
        let prompt = format!(
            "[Diff 行级批注精修]\n目标文件: `{}`\n对应改动行: `{}`\n人工审阅意见: {}\n请仅针对此批注做最小精确修正，不要修改其他无关代码或既有测试。",
            file_path,
            line_text.trim(),
            note.trim()
        );
        self.send_chat(&prompt, None, None).await
    }

    /// `/side` (`/btw`) Ephemeral Side-Chat: answers a quick question using current context snapshot
    /// WITHOUT writing to `COORDINATOR_SESSION_ID` or polluting main conversation history!
    pub async fn ask_side_question(self: &Arc<Self>, question: &str) -> Result<String> {
        let q = question.trim();
        if q.is_empty() {
            return Ok("请输入想临时旁问的问题。".into());
        }
        let aux = self.fast_aux_engine();
        let (provider, model) = if aux.enabled && !aux.base_url.trim().is_empty() && !aux.model.trim().is_empty() {
            let aux_prov = crate::types::ProviderConfig {
                id: "fast_aux_engine".into(),
                name: "极速副引擎".into(),
                kind: crate::types::ProviderKind::Custom,
                base_url: aux.base_url.trim().to_string(),
                api_key: aux.api_key.trim().to_string(),
                default_model: aux.model.trim().to_string(),
                fast_model: aux.model.trim().to_string(),
                is_default: false,
                enabled: true,
                created_at: String::new(),
                updated_at: String::new(),
            };
            (aux_prov, aux.model.trim().to_string())
        } else if let Some(provider) = self.store.get_default_provider() {
            let model = if !provider.fast_model.is_empty() {
                provider.fast_model.clone()
            } else {
                provider.default_model.clone()
            };
            (provider, model)
        } else {
            return Ok(self.ask_side_question_offline_snapshot(q));
        };
        let cwd = self.workspace_dir();
        let prof = get_profession(&self.profession_id());
        let recent = self
            .store
            .list_messages(COORDINATOR_SESSION_ID, true, 6)
            .into_iter()
            .filter(|m| m.id != "msg_welcome_0")
            .map(|m| (m.role, m.content.chars().take(600).collect::<String>()))
            .collect::<Vec<_>>();
        let mut history = recent;
        history.push((
            "user".into(),
            format!("[/side 旁白速问 · 仅作答不写入主会话历史]\n{}", q),
        ));
        let req = ByokRequest {
            provider,
            model,
            reasoning_effort: None,
            cwd,
            system_prompt: format!(
                "你是 XyzCode 旁白速答助手（/side 模式，职业：{}）。直接用简洁准确的回答解决用户临时疑问，不修改任何文件。",
                prof.name
            ),
            history,
            user_images: vec![],
            read_only: true,
            allow_shell: false,
            allow_dispatch: false,
            enforce_guardrails: true,
            protect_existing_tests: true,
            allow_outside_workspace: false,
            max_steps: 2,
            token_cap_tau: 60_000,
            steer_queue: None,
            vault: None,
            mounted_packs: None,
            desktop_active: None,
            desktop_paused: None,
            write_globs: vec![],
            mcp_store: None,
            cancel_flag: None,
            reasoning_sink: None,
            live_tool_calls: None,
            live_steps: None,
        };
        let res = run_byok_agent(req, |_| {}, |_| {}).await;
        if res.ok && !res.content.trim().is_empty() {
            Ok(res.content)
        } else {
            Ok(res.error.unwrap_or_else(|| self.ask_side_question_offline_snapshot(q)))
        }
    }

    pub async fn ask_side_question_sync_fallback(self: &Arc<Self>, question: &str) -> String {
        self.ask_side_question(question)
            .await
            .unwrap_or_else(|e| format!("旁白速答失败: {}", e))
    }

    fn ask_side_question_offline_snapshot(&self, q: &str) -> String {
        let recall = self.store.search_recall(q, Some(COORDINATOR_SESSION_ID), 2);
        let bank = self.query_bank_ranked(q, 2);
        let mut lines = vec![format!("[/side 本地零污染快照] 尚未配置在线模型，已从本地知识库速查「{}」：", q)];
        for b in bank {
            lines.push(format!("- 上下文银行 #{} · {}：{}", b.shortcut, b.title, b.content.chars().take(90).collect::<String>()));
        }
        for r in recall {
            lines.push(format!("- 历史原文 Turn #{}：{}", r.turn, r.snippet));
        }
        if lines.len() == 1 {
            lines.push("- 未命中本地词条；在「模型 & CLI」配置 API Key 后可实时旁白推理。".into());
        }
        lines.join("\n")
    }

    /// `/new-part` Clean Part Rollover: folds active main thread into a 0.12E handoff header,
    /// clears current window clutter, and preserves FTS5 verbatim history, 70/30 ledger & Context Bank!
    pub fn start_new_conversation_part(&self, part_title: Option<&str>) -> Result<String> {
        let all_active = self.store.list_messages(COORDINATOR_SESSION_ID, true, 200);
        let non_welcome: Vec<ChatMessage> = all_active
            .into_iter()
            .filter(|m| m.id != "msg_welcome_0")
            .collect();
        let archived_count = non_welcome.len();
        let ledger = self.store.list_ledger(true);
        let dead_ends = self.store.list_dead_ends();
        if !non_welcome.is_empty() {
            let header = build_segment_handoff_header(&non_welcome, None, &ledger, &dead_ends, &[]);
            let _ = self.store.set_meta("latest_segment_handoff", &header);
            let _ = self.store.soft_compact(COORDINATOR_SESSION_ID, 0);
        }
        let label = part_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("新对话分节");
        let banner = format!(
            "—— 已开启新分节「{}」(/new-part) ——\n已将前序 {} 条对话平滑折叠进 0.12E 换段摘要；长期 70/30 记忆账本、上下文银行、历史原文 FTS5 检索与桌宠状态完整保留，本节以轻装上下文继续。",
            label, archived_count
        );
        let divider_msg = ChatMessage {
            id: format!("msg_part_{}", &Uuid::new_v4().to_string()[..8]),
            session_id: COORDINATOR_SESSION_ID.into(),
            turn: self.store.next_turn(COORDINATOR_SESSION_ID),
            role: "assistant".into(),
            content: banner.clone(),
            mode: self.mode(),
            tool_calls: vec![],
            dispatched_task_ids: vec![],
            model_label: Some("XyzCode /new-part".into()),
            reasoning_summary: None,
            plan_steps: vec![],
            artifacts: vec![],
            turn_metrics: None,
            compacted: false,
            created_at: Utc::now().to_rfc3339(),
        };
        self.store.append_message(&divider_msg)?;
        // XyzCode defense: clear stale busy/heartbeat/streaming state on clean part rollover!
        self.coordinator_cancel.store(false, Ordering::SeqCst);
        if let Ok(mut sp) = self.streaming_preview.lock() {
            sp.clear();
        }
        if let Ok(mut sr) = self.streaming_reasoning.lock() {
            sr.clear();
        }
        if let Ok(mut lt) = self.live_tool_calls.lock() {
            lt.clear();
        }
        if let Ok(mut ls) = self.live_plan_steps.lock() {
            ls.clear();
        }
        if let Ok(mut hb) = self.live_heartbeat.lock() {
            hb.clear();
        }
        self.record_companion_merit(
            CompanionAction::Compacting,
            10,
            GeneAxis::Guard,
            Some(&format!("开启新分节「{}」", label)),
        );
        Ok(banner)
    }

    /// Evaluates Bunny-inspired `0.60E / 0.95E` context waterline metrics for the permanent coordinator thread.
    pub fn context_waterline(&self) -> WaterlineMetrics {
        let active = self.store.list_messages(COORDINATOR_SESSION_ID, true, 120);
        let total = self.store.count_messages(COORDINATOR_SESSION_ID);
        evaluate_waterline(&active, total, DEFAULT_EFFECTIVE_WINDOW_TOKENS)
    }

    /// Permanent continuous Coordinator / Direct Chat entrypoint (text-only convenience wrapper).
    pub async fn send_chat(
        self: &Arc<Self>,
        content: &str,
        external_cli: Option<&str>,
        command_id: Option<&str>,
    ) -> Result<ChatMessage> {
        self.send_chat_with_images(content, vec![], external_cli, command_id)
            .await
    }

    /// Permanent continuous Coordinator / Direct Chat entrypoint with Multimodal Vision attachments & Bunny 0.60E Async Compaction.
    pub async fn send_chat_with_images(
        self: &Arc<Self>,
        content: &str,
        user_images: Vec<ImageAttachment>,
        external_cli: Option<&str>,
        command_id: Option<&str>,
    ) -> Result<ChatMessage> {
        struct CoordinatorBusyGuard(Arc<FocusOrchestrator>);
        impl Drop for CoordinatorBusyGuard {
            fn drop(&mut self) {
                self.0.coordinator_busy.store(false, Ordering::SeqCst);
                if let Ok(mut sp) = self.0.streaming_preview.lock() {
                    sp.clear();
                }
                if let Ok(mut sr) = self.0.streaming_reasoning.lock() {
                    sr.clear();
                }
                if let Ok(mut lt) = self.0.live_tool_calls.lock() {
                    lt.clear();
                }
                if let Ok(mut ls) = self.0.live_plan_steps.lock() {
                    ls.clear();
                }
                if let Ok(mut hb) = self.0.live_heartbeat.lock() {
                    hb.clear();
                }
                if let Ok(mut t0) = self.0.live_turn_started.lock() {
                    *t0 = None;
                }
            }
        }
        // Atomic re-entrancy guard: prevent concurrent `send_chat` calls from clobbering shared streaming state!
        if self.coordinator_busy.swap(true, Ordering::SeqCst) {
            return Err(anyhow::anyhow!(
                "主控正在执行上一轮对话，请等待完成或发送 Enter-Steer 中途纠偏"
            ));
        }
        if let Ok(mut t0) = self.live_turn_started.lock() {
            *t0 = Some(std::time::Instant::now());
        }
        let _busy_guard = CoordinatorBusyGuard(Arc::clone(self));
        let res = self
            .send_chat_inner(content, user_images, external_cli, command_id, 0)
            .await;
        // Turn-scoped cognitive lens (`turn_lens`) automatically clears after the turn finishes!
        if self.active_cognitive_lenses().turn_lens.is_some() {
            let _ = self.set_turn_cognitive_lens(None);
        }
        res
    }

    async fn send_chat_inner(
        self: &Arc<Self>,
        content: &str,
        user_images: Vec<ImageAttachment>,
        external_cli: Option<&str>,
        command_id: Option<&str>,
        chain_depth: u8,
    ) -> Result<ChatMessage> {
        if let Some(cid) = command_id {
            if !self.store.claim_command(cid, "chat") {
                let latest = self.store.list_messages(COORDINATOR_SESSION_ID, false, 1);
                if let Some(m) = latest.into_iter().last() {
                    return Ok(m);
                }
            }
        }

        let mode = self.mode();
        let cwd = self.workspace_dir();
        let turn = self.store.next_turn(COORDINATOR_SESSION_ID);
        let img_note = if user_images.is_empty() {
            String::new()
        } else {
            let names: Vec<String> = user_images
                .iter()
                .map(|i| format!("{} ({}x{})", i.label, i.width, i.height))
                .collect();
            format!("\n[附带视觉图像: {}]", names.join(", "))
        };
        let user_msg = ChatMessage {
            id: format!("msg_{}", &Uuid::new_v4().to_string()[..8]),
            session_id: COORDINATOR_SESSION_ID.into(),
            turn,
            role: "user".into(),
            content: format!("{}{}", content.trim(), img_note),
            mode,
            tool_calls: vec![],
            dispatched_task_ids: vec![],
            model_label: None,
            reasoning_summary: None,
            plan_steps: vec![],
            artifacts: vec![],
            turn_metrics: None,
            compacted: false,
            created_at: Utc::now().to_rfc3339(),
        };
        self.store.append_message(&user_msg)?;

        // Bunny ARCHIVE #2: Zero-cost deterministic rare-word clue scanner BEFORE LLM call (`0.47 -> 0.65` BEAM 1M lever!)
        let rare_terms = extract_rare_clue_terms(content);
        let mut recall_hits = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();
        for term in rare_terms.iter().take(3) {
            for hit in self.store.search_recall(term, Some(COORDINATOR_SESSION_ID), 1) {
                if hit.message_id != user_msg.id && seen_ids.insert(hit.message_id.clone()) {
                    recall_hits.push(hit);
                }
            }
        }
        if recall_hits.is_empty() {
            for hit in self.store.search_recall(content, Some(COORDINATOR_SESSION_ID), 2) {
                if hit.message_id != user_msg.id && seen_ids.insert(hit.message_id.clone()) {
                    recall_hits.push(hit);
                }
            }
        }
        recall_hits.truncate(4);

        self.coordinator_cancel.store(false, Ordering::SeqCst);
        self.coordinator_busy.store(true, Ordering::SeqCst);
        self.set_companion_live_action(CompanionAction::Thinking, 12);
        if let Ok(mut sp) = self.streaming_preview.lock() {
            sp.clear();
        }
        if let Ok(mut sr) = self.streaming_reasoning.lock() {
            sr.clear();
        }
        if let Ok(mut lt) = self.live_tool_calls.lock() {
            lt.clear();
        }
        if let Ok(mut ls) = self.live_plan_steps.lock() {
            ls.clear();
        }

        // 0-Token Habit Learner: silently track repeatable phrases across sessions
        for phrase in extract_habit_phrases(content) {
            self.store.record_habit_phrase(&phrase);
        }

        // L0 FS-Direct: expand any `@path/to/file` mentions with zero shell wake
        let (fs_enriched, attached_files) = self.expand_at_mentions_fs_direct(content);
        // Context Bank: expand any inline `#shortcut` references & bump habit usage count
        let bank_all = self.store.list_bank_entries();
        let (mut enriched_prompt, used_bank_ids) = expand_hash_shortcuts(&fs_enriched, &bank_all);
        for bid in used_bank_ids {
            let _ = self.store.bump_bank_use(&bid);
        }

        // Pet SQLite Anti-Amnesia Bridge: when user sends a short continuation ("继续"/"进展到哪了")
        // across sessions, silently inject previous SQLite anchor context & learned taste constraints!
        let pet_brief = self.pet_session_relay_brief();
        let pet_tastes = self.pet_taste_rules();
        if let Some(bridge) = crate::pet_brain::build_anti_amnesia_injection(
            content,
            &pet_brief,
            &pet_tastes,
        ) {
            enriched_prompt = format!("{}\n\n{}", bridge, enriched_prompt);
            if let Ok(mut rt) = self.companion_rt.lock() {
                rt.trigger_action(
                    CompanionAction::Thinking,
                    Some("🐾 已从 SQLite 召回上次进度与你的红线，无缝接上！".into()),
                    0,
                    false,
                    7,
                );
            }
        }

        // v3.0 Privacy Shield (PII Vault): redact confidential entities locally BEFORE cloud LLM call!
        let (redacted_prompt, pii_redacted_n) = self.redact_with_pii_shield(&enriched_prompt);
        if pii_redacted_n > 0 {
            enriched_prompt = redacted_prompt;
        }

        // v3.0 Phase 2 Moodboard: when prompt references `@moodboard`, attach pinned visual reference wall images!
        let mut effective_images = user_images;
        if enriched_prompt.contains("@moodboard") {
            for mimg in self.list_moodboard_images().into_iter().take(4) {
                effective_images.push(mimg);
            }
        }

        let mut turn_passed = true;
        let mut turn_circuit_broken = false;

        let result_msg = if let Some(cli_id) = external_cli.filter(|s| !s.is_empty()) {
            let res = if let Some(spec) = self.custom_cli_agents().into_iter().find(|c| c.id == cli_id) {
                crate::agent::run_custom_cli_agent(&spec, &cwd, &enriched_prompt)
            } else {
                run_external_cli(cli_id, &cwd, &enriched_prompt)
            };
            turn_passed = res.is_ok();
            ChatMessage {
                id: format!("msg_{}", &Uuid::new_v4().to_string()[..8]),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: self.store.next_turn(COORDINATOR_SESSION_ID),
                role: "assistant".into(),
                content: match res {
                    Ok(txt) => txt,
                    Err(e) => format!("[外部 CLI 错误] {}", e),
                },
                mode,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: Some(format!("CLI: {}", cli_id)),
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: Utc::now().to_rfc3339(),
            }
        } else if let Some(provider) = self.store.get_default_provider() {
            let g = self.store.get_guardrails();
            let prof = self.resolved_profession();
            let ledger = self.store.list_ledger(true);
            let ledger_ids: Vec<String> = ledger.iter().map(|r| r.id.clone()).collect();
            self.store.bump_ledger_hits_batch(&ledger_ids);
            let dead_ends = self.store.list_dead_ends();
            // Bump `hit_count` for any Dead-End tombstones actively guarding this turn's prompt!
            let prompt_low = content.to_lowercase();
            for mut de in dead_ends.iter().take(6).cloned() {
                let sig = de.problem.to_lowercase();
                let kw: String = sig.chars().take(10).collect();
                if kw.chars().count() >= 3 && prompt_low.contains(&kw) {
                    de.hit_count = de.hit_count.saturating_add(1);
                    let _ = self.store.save_dead_end(&de);
                }
            }
            // Bunny 4-Zone In-Window Layout:
            // Zone 1: Frozen System Prompt + Tools + 3-State Capability Packs + External MCP + Project Rules + Role Mode + RepoMap
            let role_mode = self.active_role_mode();
            let mut cap_section = self.capability_prompt_section();
            let mcp_section = self.external_mcp_prompt_section();
            if !mcp_section.is_empty() {
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&mcp_section);
            }
            let rules_report = self.evaluate_workspace_rules(&attached_files);
            if !rules_report.prompt_block.is_empty() {
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&rules_report.prompt_block);
            }
            let slot_idx = self.active_prof_role_slot_idx();
            if let Some((slot_name, slot_dir)) = prof.role_slots.get(slot_idx) {
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&format!(
                    "【当前职业阶段焦点：{} · {}】\n{}",
                    prof.name, slot_name, slot_dir
                ));
            }
            let anchor_bible = self.get_anchor_bible();
            if !anchor_bible.trim().is_empty() {
                let bmeta = self.active_anchor_bible_meta();
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&format!(
                    "【{}（全流程硬锁定 · 严禁漂移）】\n{}",
                    bmeta.title,
                    anchor_bible.trim()
                ));
            }
            if !role_mode.system_directive.is_empty() {
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&format!("【当前工具权限模式：{}】\n{}", role_mode.name, role_mode.system_directive));
            }
            if self.repo_map_attached() {
                let rmap = self.build_workspace_repo_map();
                if !rmap.markdown.is_empty() {
                    if !cap_section.is_empty() {
                        cap_section.push_str("\n\n");
                    }
                    cap_section.push_str(&rmap.markdown);
                }
            }
            // v3.1: 0-LLM Turn-1 Living Pages + Directives + 4-Way Epistemic Recall + Disposition!
            let (epistemic_block, _recall_trace) = self.epistemic_prompt_bundle(content);
            if !epistemic_block.is_empty() {
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&epistemic_block);
            }
            // XyzCode Command-Aware Pet Stance Reaction (<0.5ms, 0 LLM tokens!)
            let _ = self.pet_react_to_command(content, false);
            // XyzCode Cognitive Lens (max 2 principles) + Personal Compound Handbook
            let lens_block = self.cognitive_lens_prompt_section();
            if !lens_block.is_empty() {
                if !cap_section.is_empty() {
                    cap_section.push_str("\n\n");
                }
                cap_section.push_str(&lens_block);
            }
            // Electronic Pet stuck-debugging gentle nudge: >= 2 consecutive debug turns without First Principles
            let lens_st = self.active_cognitive_lenses();
            if lens_st.turn_lens.as_deref() != Some("first_principles")
                && lens_st.base_lens.as_deref() != Some("first_principles")
            {
                let dbg_cues = ["报错", "panic", "bug", "失败", "还是错", "排查", "error"];
                let lc_cur = content.to_lowercase();
                if dbg_cues.iter().any(|c| lc_cur.contains(c)) {
                    let prev_dbg = self
                        .store
                        .list_messages(COORDINATOR_SESSION_ID, true, 8)
                        .into_iter()
                        .filter(|m| m.role == "user")
                        .rev()
                        .skip(1)
                        .take(2)
                        .any(|m| {
                            let ml = m.content.to_lowercase();
                            dbg_cues.iter().any(|c| ml.contains(c))
                        });
                    if prev_dbg {
                        if let Ok(mut rt) = self.companion_rt.lock() {
                            rt.trigger_action(
                                CompanionAction::Thinking,
                                Some("卡住啦？点「调参 ▾」切「第一性原理」先复现抓根因试试~".into()),
                                0,
                                false,
                                12,
                            );
                        }
                    }
                }
            }
            let hc_refs: Vec<&str> = prof.hard_constraints.iter().map(String::as_str).collect();
            let sys_prompt = build_coordinator_system_prompt(mode, &cwd, &prof.name, &hc_refs, &cap_section, &ledger, &dead_ends, &recall_hits);

            // Zone 2 + Zone 3: Optional pre-computed 0.12E Handoff Header + Non-Contiguous Jump-Back + Recent Full Turns
            let mut history: Vec<(String, String)> = Vec::new();
            if let Some(handoff) = self.store.get_meta("latest_segment_handoff") {
                if !handoff.trim().is_empty() {
                    history.push(("system".into(), handoff));
                }
            }
            // v3.1 `scan.py` non-contiguous earlier turn jump-back for back-reference cues ("回到刚才/上次那版")
            let all_earlier = self.store.list_messages(COORDINATOR_SESSION_ID, false, 80);
            let older_slice_end = all_earlier.len().saturating_sub(24);
            if older_slice_end > 0 {
                let jump_turns = select_non_contiguous_related_turns(
                    content,
                    &all_earlier[..older_slice_end],
                    3,
                    3_200,
                );
                if !jump_turns.is_empty() {
                    let mut jb = String::from("【跨轮非连续回溯（关联早期原话）】\n");
                    for jm in jump_turns {
                        jb.push_str(&format!(
                            "- Turn #{} ({}): {}\n",
                            jm.turn,
                            jm.role,
                            jm.content.chars().take(600).collect::<String>()
                        ));
                    }
                    history.push(("system".into(), jb));
                }
            }
            for m in self
                .store
                .list_messages(COORDINATOR_SESSION_ID, true, 24)
                .into_iter()
                .filter(|m| m.id != "msg_welcome_0")
            {
                history.push((m.role, m.content));
            }
            if let Some(last) = history.last_mut() {
                if last.0 == "user" && enriched_prompt != content {
                    last.1 = enriched_prompt.clone();
                }
            }
            // v3.1 `scan.py` zero-token repeated boilerplate line stripper (keeps first occurrence only!)
            let (deduped_history, _stripped_lines) = strip_repeated_boilerplate_lines(&history, 4);
            history = deduped_history;

            // Bunny 0.95E Hard Guardrail: deterministic emergency rule trim before hitting model limit
            let wl = self.context_waterline();
            if wl.zone == WaterlineZone::HardGuardrail {
                history = emergency_rule_trim(&history, 8, 96_000);
            }

            let model_name = provider.default_model.clone();
            let effort = self.reasoning_effort();
            let label = match effort.as_api_str() {
                Some(e) => format!("{}/{} ({})", provider.name, model_name, e),
                None => format!("{}/{}", provider.name, model_name),
            };
            let perm = self.permission_level();
            let eff_read_only = match perm {
                crate::types::PermissionLevel::ReadOnly => true,
                crate::types::PermissionLevel::FullAccess => false,
                crate::types::PermissionLevel::WorkspaceDefault => role_mode.read_only,
            };
            let eff_allow_shell = match perm {
                crate::types::PermissionLevel::ReadOnly => false,
                crate::types::PermissionLevel::FullAccess => true,
                crate::types::PermissionLevel::WorkspaceDefault => role_mode.allow_shell,
            };
            let eff_guardrails = match perm {
                crate::types::PermissionLevel::FullAccess => false,
                _ => g.enforce_high_stakes,
            };
            let eff_outside = perm == crate::types::PermissionLevel::FullAccess;

            let req = ByokRequest {
                provider,
                model: model_name,
                reasoning_effort: effort.as_api_str().map(String::from),
                cwd: cwd.clone(),
                system_prompt: sys_prompt,
                history,
                user_images: effective_images,
                read_only: eff_read_only,
                allow_shell: eff_allow_shell,
                allow_dispatch: mode == InteractionMode::Steward && role_mode.allow_dispatch && !eff_read_only,
                enforce_guardrails: eff_guardrails,
                protect_existing_tests: g.protect_existing_tests && !eff_outside,
                allow_outside_workspace: eff_outside,
                max_steps: g.max_agent_steps.clamp(8, 60),
                token_cap_tau: g.task_token_hard_cap_tau,
                steer_queue: Some(Arc::clone(&self.steer_queue)),
                vault: Some(Arc::clone(&self.secrets_vault)),
                mounted_packs: Some(Arc::clone(&self.mounted_packs)),
                desktop_active: Some(Arc::clone(&self.desktop_control_active)),
                desktop_paused: Some(Arc::clone(&self.desktop_control_paused)),
                write_globs: role_mode.write_globs.clone(),
                mcp_store: Some(Arc::clone(&self.store)),
                cancel_flag: Some(Arc::clone(&self.coordinator_cancel)),
                reasoning_sink: Some(Arc::clone(&self.streaming_reasoning)),
                live_tool_calls: Some(Arc::clone(&self.live_tool_calls)),
                live_steps: Some(Arc::clone(&self.live_plan_steps)),
            };

            let orch_ref = Arc::clone(self);
            let res = run_byok_agent(
                req,
                |delta| {
                    if let Ok(mut sp) = orch_ref.streaming_preview.lock() {
                        sp.push_str(delta);
                    }
                },
                |beat| {
                    if let Ok(mut hb) = orch_ref.live_heartbeat.lock() {
                        *hb = beat.to_string();
                    }
                },
            )
            .await;

            self.aci_chars_saved.fetch_add(res.aci_chars_saved, Ordering::Relaxed);
            turn_passed = res.ok;
            turn_circuit_broken = res.blocked_high_stakes.is_some();

            // F4: Record FS-Direct vs Compute-Exec decoupled telemetry + Live Digital Egg Companion Actions!
            for tc in &res.tool_calls {
                if tc.status == "blocked" {
                    self.record_companion_merit(
                        CompanionAction::Guarding,
                        25,
                        GeneAxis::Guard,
                        Some(&format!("拦截高危工具调用：{}", tc.name)),
                    );
                } else if matches!(tc.name.as_str(), "write_file" | "edit_file") {
                    self.store.record_telemetry("fs_direct", "L0 FS", 0, 0);
                    self.record_companion_merit(CompanionAction::Coding, 5, GeneAxis::Coding, None);
                } else if matches!(tc.name.as_str(), "read_file" | "glob_files" | "grep_files") {
                    self.store.record_telemetry("fs_direct", "L0 FS", 0, 0);
                } else if tc.name == "inspect_image" {
                    self.store.record_telemetry("fs_direct", "L0 FS", 0, 0);
                    self.record_companion_merit(CompanionAction::Exploring, 4, GeneAxis::Explore, None);
                } else if matches!(
                    tc.name.as_str(),
                    "browser_fetch" | "browser_inspect" | "desktop_screenshot" | "desktop_windows"
                ) {
                    let attach = (tc.duration_ms / 4).clamp(1, 50);
                    let handoff = (tc.duration_ms / 10).clamp(1, 20);
                    self.store.record_telemetry("compute_exec", "L1 Local", attach, handoff);
                    self.record_companion_merit(CompanionAction::Exploring, 4, GeneAxis::Explore, None);
                } else if matches!(tc.name.as_str(), "run_shell" | "desktop_clipboard" | "desktop_action") {
                    let attach = (tc.duration_ms / 4).clamp(1, 50);
                    let handoff = (tc.duration_ms / 10).clamp(1, 20);
                    self.store.record_telemetry("compute_exec", "L1 Local", attach, handoff);
                    self.record_companion_merit(CompanionAction::RunningShell, 4, GeneAxis::Command, None);
                }
            }
            if res.tool_calls.is_empty() && res.ok {
                self.record_companion_merit(CompanionAction::Coding, 5, GeneAxis::Coding, None);
            }
            // v3.1: 5th-Layer Procedural Skill Muscle Memory from recovered tool calls!
            self.record_procedural_skill_from_tools(&res.tool_calls, turn);
            // v3.1: Append-only Epistemic Experience retain (never overwritten by compaction!)
            if res.ok && content.chars().count() >= 18 {
                let summary_ep = format!(
                    "Turn #{} 任务「{}」已完成（工具调用 {} 次）",
                    turn,
                    content.lines().next().unwrap_or("").chars().take(120).collect::<String>(),
                    res.tool_calls.len()
                );
                let _ = self.epistemic_retain(
                    None,
                    crate::epistemic_memory::MemoryFactType::Experience,
                    &summary_ep,
                    "coordinator_turn",
                    vec!["scope:main".into()],
                    Some(COORDINATOR_SESSION_ID.into()),
                    Some(turn),
                    None,
                );
            }

            // Spawn any background tasks requested by Steward tool calls
            let mut dispatched_ids = Vec::new();
            for d in res.dispatches {
                if let Ok(t) = self.dispatch_task(
                    &d.title,
                    &d.prompt,
                    &d.acceptance_criteria,
                    d.expected_files,
                    vec![],
                    false,
                    None,
                    None,
                ) {
                    dispatched_ids.push(t.id);
                }
            }

            // Capture Hidden Git Ref Checkpoint in Direct mode after file edits
            if mode == InteractionMode::Direct && res.ok {
                if let Some(ckpt) = create_hidden_checkpoint(&cwd, COORDINATOR_SESSION_ID, turn, content) {
                    let _ = self.store.add_checkpoint(&ckpt);
                }
            }

            let final_reply_text = if res.ok {
                let (restored, _) = self.restore_with_pii_shield(&res.content);
                restored
            } else if res.content.trim().is_empty() {
                format!("[提示] {}", res.error.unwrap_or_default())
            } else {
                let (restored, _) = self.restore_with_pii_shield(&res.content);
                format!("{}\n\n[提示] {}", restored, res.error.unwrap_or_default())
            };

            ChatMessage {
                id: format!("msg_{}", &Uuid::new_v4().to_string()[..8]),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: self.store.next_turn(COORDINATOR_SESSION_ID),
                role: "assistant".into(),
                content: final_reply_text,
                mode,
                tool_calls: res.tool_calls,
                dispatched_task_ids: dispatched_ids,
                model_label: Some(label),
                reasoning_summary: res.reasoning_summary,
                plan_steps: res.plan_steps,
                artifacts: res.artifacts,
                turn_metrics: Some(res.turn_metrics),
                compacted: false,
                created_at: Utc::now().to_rfc3339(),
            }
        } else {
            ChatMessage {
                id: format!("msg_{}", &Uuid::new_v4().to_string()[..8]),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: self.store.next_turn(COORDINATOR_SESSION_ID),
                role: "assistant".into(),
                content: "尚未配置 BYOK 模型 API Key。请点击左侧「模型 & CLI」选择 DeepSeek / MiniMax / 智谱 GLM / OpenAI / Ollama 填入 Key 即可立刻开工！".into(),
                mode,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: Some("XyzCode System".into()),
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: Utc::now().to_rfc3339(),
            }
        };

        self.store.append_message(&result_msg)?;

        // Speculative Next-Move Queue on Main Thread ("coordinator"):
        // Safely auto-chains Turn +1 / +2 (capped at depth 3) when current turn completes!
        if chain_depth < 3 {
            if let Some(next_mv) = self.apply_speculative_gate("coordinator", turn_passed, turn_circuit_broken) {
                let chained_prompt = format!(
                    "[预言机主线自动连招 Step +{} · {}]\n{}",
                    next_mv.step_order,
                    next_mv.condition.short_tag(),
                    next_mv.prompt
                );
                return Box::pin(self.send_chat_inner(&chained_prompt, vec![], external_cli, None, chain_depth + 1)).await;
            }
        }

        // Bunny 0.60E Async Soft Compaction: runs strictly AFTER `append_message(&result_msg)` and after
        // speculative chaining settles so it NEVER races with the next turn or omits the latest assistant reply!
        let post_wl = self.context_waterline();
        if post_wl.zone != WaterlineZone::PrefixCacheReuse || post_wl.active_messages >= 28 {
            let orch_bg = Arc::clone(self);
            let ledger_snap = self.store.list_ledger(true);
            let dead_snap = self.store.list_dead_ends();
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let all_active = orch_bg.store.list_messages(COORDINATOR_SESSION_ID, true, 120);
                    let split_idx = safe_work_piece_split_index(&all_active, 10);
                    if split_idx >= 3 {
                        let keep_recent = all_active.len().saturating_sub(split_idx).max(6);
                        let to_archive = &all_active[..split_idx];
                        let header = build_segment_handoff_header(
                            to_archive,
                            None,
                            &ledger_snap,
                            &dead_snap,
                            &[],
                        );
                        let _ = orch_bg.store.set_meta("latest_segment_handoff", &header);
                        let _ = orch_bg.store.soft_compact(COORDINATOR_SESSION_ID, keep_recent as u32);
                        orch_bg.record_companion_merit(
                            CompanionAction::Compacting,
                            15,
                            GeneAxis::Guard,
                            Some("完成 0.60E 完整工作块无感软压换段"),
                        );
                    }
                });
            }
        }

        Ok(result_msg)
    }

}

/// Validates an SSH host / jump host specification (`user@host`, `host:port`, IPv4/hostname)
/// rejecting shell metacharacters, whitespace, and leading `-` option injection.
fn is_safe_ssh_host_spec(spec: &str) -> bool {
    let s = spec.trim();
    if s.is_empty() || s.len() > 128 || s.starts_with('-') {
        return false;
    }
    s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | ':'))
}

#[cfg(test)]
mod tests {
    use super::is_safe_ssh_host_spec;

    #[test]
    fn test_ssh_host_spec_blocks_injection() {
        assert!(is_safe_ssh_host_spec("root@10.0.0.5"));
        assert!(is_safe_ssh_host_spec("dev@gpu-box.internal:2222"));
        assert!(!is_safe_ssh_host_spec("-oProxyCommand=calc"));
        assert!(!is_safe_ssh_host_spec("host; rm -rf /"));
        assert!(!is_safe_ssh_host_spec("host $(whoami)"));
        assert!(!is_safe_ssh_host_spec(""));
    }
}


fn build_coordinator_system_prompt(
    mode: InteractionMode,
    cwd: &Path,
    profession_name: &str,
    hard_constraints: &[&str],
    capability_section: &str,
    ledger: &[LedgerEntry],
    dead_ends: &[DeadEndEntry],
    recall_hits: &[VerbatimRecallHit],
) -> String {
    let mode_desc = match mode {
        InteractionMode::Direct => "【单线直聊模式 (K=1)】直接用工具高效完成修改与回答，零协调税，不要拆单绕弯。",
        InteractionMode::Steward => "【常驻管家模式 (K>=3)】简单问题直接作答；涉及多条独立并行任务时调用 `dispatch_background_task` 派发给隔离 Worker，汇报控制在 450 字金字塔结论以内。",
    };
    let mut parts = vec![
        format!("你是 XyzCode (纯 Rust 原生专注工作台) 常驻 AI 管家，当前职业场景：{}。", profession_name),
        format!("当前工作区：{}", cwd.to_string_lossy()),
        mode_desc.to_string(),
        "【XyzCode 结构化输出规范】面对 3 步以上的复杂任务，优先调用 `update_steps` 向用户展示实时步骤进度清单并在推进中同步更新状态；需要输出长篇架构设计、分析汇总或验收报告时，调用 `create_artifact` 生成可阅读的文档卡片而非在聊天中刷屏；回复中善用标题、Markdown 表格、代码块、GitHub 提示框 (`> [!TIP]`) 与精准文件路径。".to_string(),
        format!("【职业硬约束】\n{}", hard_constraints.iter().map(|c| format!("- {}", c)).collect::<Vec<_>>().join("\n")),
    ];
    if !capability_section.trim().is_empty() {
        parts.push(capability_section.to_string());
    }
    if !ledger.is_empty() {
        parts.push(format_ledger_70_30_buckets(ledger, 16));
    }
    if !dead_ends.is_empty() {
        let lines: Vec<String> = dead_ends
            .iter()
            .take(6)
            .map(|d| format!("- {}：避开「{}」（{}）", d.problem, d.attempted_approach, d.reason))
            .collect();
        parts.push(format!("【Dead-End 负样本墓碑（严禁重复踩坑）】\n{}", lines.join("\n")));
    }
    if !recall_hits.is_empty() {
        let lines: Vec<String> = recall_hits
            .iter()
            .map(|h| format!("- [Turn #{}] {}", h.turn, h.snippet))
            .collect();
        parts.push(format!("【SQLite FTS5 跨期原文回查命中】\n{}", lines.join("\n")));
    }
    parts.join("\n\n")
}
