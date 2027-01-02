//! Isolated Worker dispatch, Git Worktree lifecycle, 4-stage verification, auto-rework & L2 emission.

use super::FocusOrchestrator;
use crate::agent::{run_byok_agent, run_external_cli, ByokRequest};
use crate::git::{
    compute_workspace_tree_sha, create_hidden_checkpoint, create_isolated_worktree,
};
use crate::goldmines::{
    audit_git_diff_against_contract, diagnose_failure_layer, evaluate_honest_exit,
    stage_permission_boundary, FailureContext, PipelineStage,
};
use crate::notify::NotifyEventKind;
use crate::professions::get_profession;
use crate::tools::{detect_high_stakes, execute_sandboxed_shell};
use crate::types::{
    ComputeProfile, ComputeSpec, FailureDiagnosis, HonestExitKind, OutboxItem, OutboxLevel, Task,
    TaskStatus, TaskTrace, TokenLedger, DEFAULT_L2_MAX_CHARS,
};
use anyhow::Result;
use chrono::Utc;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};
use std::time::Instant;
use uuid::Uuid;

fn worker_cancel_registry() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static REG: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn acquire_worker_cancel_flag(task_id: &str) -> Arc<AtomicBool> {
    let mut reg = worker_cancel_registry().lock().unwrap_or_else(|e| e.into_inner());
    let flag = Arc::new(AtomicBool::new(false));
    reg.insert(task_id.to_string(), Arc::clone(&flag));
    flag
}

fn release_worker_cancel_flag(task_id: &str) {
    let mut reg = worker_cancel_registry().lock().unwrap_or_else(|e| e.into_inner());
    reg.remove(task_id);
}

impl FocusOrchestrator {
    /// Signals a running background Worker task to abort cleanly at the next stream/tool boundary.
    pub fn cancel_worker_task(&self, task_id: &str) -> bool {
        let reg = worker_cancel_registry().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(flag) = reg.get(task_id) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
    /// Dispatches a background isolated Worker task (with explicit ComputeSpec, Worktree isolation & 7 Goldmines).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_task(
        self: &Arc<Self>,
        title: &str,
        prompt: &str,
        acceptance_criteria: &str,
        expected_files: Vec<String>,
        check_commands: Vec<String>,
        force_flagship: bool,
        external_cli: Option<String>,
        command_id: Option<&str>,
    ) -> Result<Task> {
        let spec = self.default_compute_spec();
        self.dispatch_task_with_compute(
            title,
            prompt,
            acceptance_criteria,
            expected_files,
            check_commands,
            force_flagship,
            external_cli,
            spec,
            command_id,
        )
    }

    /// F3: Dispatch Worker with explicitly declared ComputeSpec (L0 FS-Direct / L1 Local / L2 Worktree / L3 SSH·GPU).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_task_with_compute(
        self: &Arc<Self>,
        title: &str,
        prompt: &str,
        acceptance_criteria: &str,
        expected_files: Vec<String>,
        check_commands: Vec<String>,
        force_flagship: bool,
        external_cli: Option<String>,
        compute_spec: ComputeSpec,
        command_id: Option<&str>,
    ) -> Result<Task> {
        self.dispatch_task_with_provider_override(
            title,
            prompt,
            acceptance_criteria,
            expected_files,
            check_commands,
            force_flagship,
            external_cli,
            compute_spec,
            None,
            command_id,
        )
    }

    /// P1-7: Dispatches a Worker optionally pinned to a specific BYOK provider ID (used by Multi-Model Arena!).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_task_with_provider_override(
        self: &Arc<Self>,
        title: &str,
        prompt: &str,
        acceptance_criteria: &str,
        expected_files: Vec<String>,
        check_commands: Vec<String>,
        force_flagship: bool,
        external_cli: Option<String>,
        compute_spec: ComputeSpec,
        provider_override_id: Option<String>,
        command_id: Option<&str>,
    ) -> Result<Task> {
        if let Some(cid) = command_id {
            if !self.store.claim_command(cid, "dispatch") {
                if let Some(existing) = self.store.list_tasks().into_iter().next() {
                    return Ok(existing);
                }
            }
        }

        let cwd = self.workspace_dir();
        let g = self.store.get_guardrails();
        let now = Utc::now().to_rfc3339();
        let id = format!("task_{}", &Uuid::new_v4().to_string()[..8]);

        // Pre-dispatch High-Stakes Redline Guard
        if g.enforce_high_stakes {
            if let Some(reason) = detect_high_stakes(prompt) {
                let diag = diagnose_failure_layer(&FailureContext {
                    tampered_tests: &[],
                    out_of_contract_files: &[],
                    defect_history: &[],
                    max_tool_raw_chars: 0,
                    budget_fuse_tripped: false,
                    high_stakes_blocked: true,
                    error_message: &reason,
                    overlapping_workspace: false,
                });
                let task = Task {
                    id: id.clone(),
                    session_id: format!("sess_{}", id),
                    title: title.trim().to_string(),
                    cwd: cwd.to_string_lossy().to_string(),
                    prompt: prompt.to_string(),
                    acceptance_criteria: acceptance_criteria.to_string(),
                    expected_files,
                    check_commands,
                    status: TaskStatus::NeedsReview,
                    rework_count: 0,
                    escalated: false,
                    defect_history: vec![],
                    token_ledger: TokenLedger::default(),
                    token_cap_tau: g.task_token_hard_cap_tau,
                    routed_model: "高危红线拦截".into(),
                    compute_spec: compute_spec.clone(),
                    worktree: None,
                    last_summary: format!("高危红线拦截：{}", reason),
                    last_diagnosis: Some(diag.clone()),
                    live_heartbeat: None,
                    created_at: now.clone(),
                    updated_at: now.clone(),
                };
                self.store.save_task(&task)?;
                self.emit_l2_card(
                    "decision",
                    Some(task.id.clone()),
                    &format!("高危红线拦截：{}", task.title),
                    &format!("派单前命中红线：{}\n→ 确认安全后点击「拍板放行」或「忽略中止」", reason),
                    Some(diag),
                    None,
                    false,
                    true,
                )?;
                return Ok(task);
            }
        }

        // F3 & F4: Attach Git Worktree on explicit L2 profile or overlapping tasks (#16 defense!), measuring attach latency
        let overlapping = self
            .store
            .list_tasks()
            .iter()
            .any(|t| t.status.is_active() && Path::new(&t.cwd) == cwd);
        let t_attach = Instant::now();
        let want_wt = compute_spec.profile == ComputeProfile::IsolatedWorktree
            || (g.auto_worktree_on_overlap && overlapping);
        let worktree = if want_wt && compute_spec.profile != ComputeProfile::FsDirect {
            if self.auto_pull_before_worktree_enabled() {
                let _ = crate::project_config::auto_pull_ff_if_clean(&cwd);
            }
            let wt = create_isolated_worktree(&cwd, &id);
            if let Some(ref w) = wt {
                // Zero-migration `xyzcode.json` / `t3.json` `runOnWorktreeCreate` hook!
                if let Some(setup_cmd) = crate::project_config::manifest_worktree_setup_command(&cwd) {
                    let wt_dir = Path::new(&w.worktree_path);
                    let _ = crate::tools::execute_sandboxed_shell(wt_dir, &setup_cmd, false);
                }
            }
            wt
        } else {
            None
        };
        if worktree.is_some() {
            let attach_ms = t_attach.elapsed().as_millis().max(1) as u64;
            self.store
                .record_telemetry("compute_exec", compute_spec.profile.short_tag(), attach_ms, 2);
        } else if compute_spec.profile == ComputeProfile::FsDirect {
            self.store.record_telemetry("fs_direct", "L0 FS", 0, 0);
        }
        let task_cwd = worktree
            .as_ref()
            .map(|w| w.worktree_path.clone())
            .unwrap_or_else(|| cwd.to_string_lossy().to_string());

        let routed_model = if let Some(ref cli) = external_cli {
            format!("CLI:{}", cli)
        } else if let Some(p) = provider_override_id
            .as_deref()
            .and_then(|pid| self.store.list_providers().into_iter().find(|x| x.id == pid))
            .or_else(|| self.store.get_default_provider())
        {
            let m = if force_flagship || p.fast_model.is_empty() {
                &p.default_model
            } else {
                &p.fast_model
            };
            format!("{}/{}", p.name, m)
        } else {
            "未配置模型".into()
        };

        let merged_checks = if check_commands.is_empty() {
            g.default_check_commands.clone()
        } else {
            check_commands
        };

        let task = Task {
            id: id.clone(),
            session_id: format!("sess_{}", id),
            title: title.trim().to_string(),
            cwd: task_cwd,
            prompt: prompt.to_string(),
            acceptance_criteria: acceptance_criteria.to_string(),
            expected_files,
            check_commands: merged_checks,
            status: TaskStatus::Queued,
            rework_count: 0,
            escalated: force_flagship,
            defect_history: vec![],
            token_ledger: TokenLedger::default(),
            token_cap_tau: g.task_token_hard_cap_tau,
            routed_model,
            compute_spec,
            worktree,
            last_summary: "已进入后台隔离执行池...".into(),
            last_diagnosis: None,
            live_heartbeat: Some("排队等待启动".into()),
            created_at: now.clone(),
            updated_at: now,
        };
        self.store.save_task(&task)?;

        // Spawn onto tokio async pool (non-blocking UI!)
        let orch = Arc::clone(self);
        let tid = task.id.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                orch.run_worker_lifecycle_with_provider(&tid, external_cli, None, provider_override_id)
                    .await;
            });
        }

        Ok(task)
    }

    /// P1-7: Launches a 2-Contender Multi-Model Parallel Arena Race in two isolated Git Worktrees!
    #[allow(clippy::too_many_arguments)]
    pub fn launch_arena_race(
        self: &Arc<Self>,
        title: &str,
        prompt: &str,
        acceptance_criteria: &str,
        expected_files: Vec<String>,
        check_commands: Vec<String>,
        provider_a_id: &str,
        provider_b_id: &str,
    ) -> Result<crate::arena::ArenaRace> {
        let spec = ComputeSpec {
            profile: ComputeProfile::IsolatedWorktree,
            remote_target: None,
            ssh_jump_host: None,
            gpu_required: false,
        };
        let task_a = self.dispatch_task_with_provider_override(
            &format!("[Arena A] {}", title.trim()),
            prompt,
            acceptance_criteria,
            expected_files.clone(),
            check_commands.clone(),
            true,
            None,
            spec.clone(),
            Some(provider_a_id.to_string()),
            None,
        )?;
        let task_b = self.dispatch_task_with_provider_override(
            &format!("[Arena B] {}", title.trim()),
            prompt,
            acceptance_criteria,
            expected_files,
            check_commands,
            true,
            None,
            spec,
            Some(provider_b_id.to_string()),
            None,
        )?;
        crate::arena::register_arena_race(
            &self.store,
            title,
            prompt,
            &task_a,
            provider_a_id,
            &task_b,
            provider_b_id,
        )
    }

    pub async fn run_worker_lifecycle(
        self: &Arc<Self>,
        task_id: &str,
        external_cli: Option<String>,
        rework_feedback: Option<String>,
    ) {
        self.run_worker_lifecycle_with_provider(task_id, external_cli, rework_feedback, None)
            .await;
    }

    pub async fn run_worker_lifecycle_with_provider(
        self: &Arc<Self>,
        task_id: &str,
        external_cli: Option<String>,
        rework_feedback: Option<String>,
        provider_override_id: Option<String>,
    ) {
        let Some(mut task) = self.store.get_task(task_id) else { return };
        let g = self.store.get_guardrails();
        let started = Instant::now();
        // Capture honest pre-run Oracle prediction BEFORE mutating task status (prevents hindsight leakage!).
        let pre_run_pred = self.predict_task_oracle(&task);

        task.status = if rework_feedback.is_some() {
            TaskStatus::Reworking
        } else {
            TaskStatus::Running
        };
        task.live_heartbeat = Some("后台 Worker 执行中...".into());
        task.updated_at = Utc::now().to_rfc3339();
        let _ = self.store.save_task(&task);

        let cwd = PathBuf::from(&task.cwd);
        let worker_cancel = acquire_worker_cancel_flag(task_id);
        let dead_ends = self.store.list_dead_ends();
        let task_prompt_low = task.prompt.to_lowercase();
        for mut de in dead_ends.iter().take(4).cloned() {
            let sig = de.problem.to_lowercase();
            let kw: String = sig.chars().take(10).collect();
            if kw.chars().count() >= 3 && task_prompt_low.contains(&kw) {
                de.hit_count = de.hit_count.saturating_add(1);
                let _ = self.store.save_dead_end(&de);
            }
        }
        let de_block = if dead_ends.is_empty() {
            String::new()
        } else {
            let lines: Vec<String> = dead_ends
                .iter()
                .take(4)
                .map(|d| format!("- 避开「{}」（场景：{}，原因：{}）", d.attempted_approach, d.problem, d.reason))
                .collect();
            format!("\n\n【Dead-End 负样本墓碑（禁止重复踩坑）】\n{}", lines.join("\n"))
        };

        let full_prompt = match &rework_feedback {
            Some(fb) => format!("{}\n\n[上轮校验失败精确反馈]\n{}{}", task.prompt, fb, de_block),
            None => format!("{}{}", task.prompt, de_block),
        };

        let mut max_raw_chars = 0usize;
        let mut budget_tripped = false;
        let mut blocked_hs: Option<String> = None;
        let mut run_text = String::new();
        let mut run_err: Option<String> = None;

        // Goldmine #6: Fix stage boundary (never sees raw untrusted external inbox)
        let fix_boundary = stage_permission_boundary(PipelineStage::Fix);

        if let Some(ref cli) = external_cli {
            match run_external_cli(cli, &cwd, &full_prompt) {
                Ok(out) => run_text = out,
                Err(e) => run_err = Some(e),
            }
        } else if let Some(provider) = provider_override_id
            .as_deref()
            .and_then(|pid| self.store.list_providers().into_iter().find(|x| x.id == pid))
            .or_else(|| self.store.get_default_provider())
        {
            let model = if task.escalated || provider.fast_model.is_empty() {
                provider.default_model.clone()
            } else {
                provider.fast_model.clone()
            };
            let prof = get_profession(&self.profession_id());
            let effort = self.reasoning_effort();
            let rules_block = self.evaluate_workspace_rules(&task.expected_files).prompt_block;
            let mcp_block = self.external_mcp_prompt_section();
            let mut sys_p = format!(
                "你是 XyzCode 后台隔离执行器（职业规范：{}）。直接修改代码并运行验证，严禁修改 Git HEAD 中已有的旧测试文件。",
                prof.name
            );
            if !rules_block.is_empty() {
                sys_p.push_str("\n\n");
                sys_p.push_str(&rules_block);
            }
            if !mcp_block.is_empty() {
                sys_p.push_str("\n\n");
                sys_p.push_str(&mcp_block);
            }
            let perm = self.permission_level();
            let eff_outside = perm == crate::types::PermissionLevel::FullAccess;
            let req = ByokRequest {
                provider,
                model,
                reasoning_effort: effort.as_api_str().map(String::from),
                cwd: cwd.clone(),
                system_prompt: sys_p,
                history: vec![("user".into(), full_prompt)],
                user_images: vec![],
                read_only: fix_boundary.read_only || perm == crate::types::PermissionLevel::ReadOnly,
                allow_shell: fix_boundary.allow_shell && perm != crate::types::PermissionLevel::ReadOnly,
                allow_dispatch: false,
                enforce_guardrails: if eff_outside { false } else { g.enforce_high_stakes },
                protect_existing_tests: g.protect_existing_tests && !eff_outside,
                allow_outside_workspace: eff_outside,
                max_steps: g.max_agent_steps.clamp(12, 60),
                token_cap_tau: task.token_cap_tau,
                steer_queue: None,
                vault: Some(Arc::clone(&self.secrets_vault)),
                mounted_packs: Some(Arc::clone(&self.mounted_packs)),
                desktop_active: Some(Arc::clone(&self.desktop_control_active)),
                desktop_paused: Some(Arc::clone(&self.desktop_control_paused)),
                write_globs: vec![],
                mcp_store: Some(Arc::clone(&self.store)),
                cancel_flag: Some(Arc::clone(&worker_cancel)),
                reasoning_sink: None,
                live_tool_calls: None,
                live_steps: None,
            };
            let res = run_byok_agent(req, |_| {}, |_| {}).await;
            task.token_ledger.uncached_input += res.usage.uncached_input;
            task.token_ledger.cache_read += res.usage.cache_read;
            task.token_ledger.output += res.usage.output;
            task.token_ledger.weighted_tau += res.usage.weighted_tau;
            task.token_ledger.requests += res.usage.requests;
            max_raw_chars = res.max_raw_tool_chars;
            budget_tripped = res.budget_fuse_tripped;
            blocked_hs = res.blocked_high_stakes;
            run_text = res.content;
            run_err = res.error;
            self.aci_chars_saved.fetch_add(res.aci_chars_saved, Ordering::Relaxed);

            // F4: Record FS-Direct vs Compute-Exec decoupled telemetry for every tool call
            for tc in &res.tool_calls {
                if matches!(
                    tc.name.as_str(),
                    "read_file" | "write_file" | "edit_file" | "glob_files" | "grep_files"
                ) {
                    self.store.record_telemetry("fs_direct", "L0 FS", 0, 0);
                } else if tc.name == "run_shell" {
                    let attach = (tc.duration_ms / 4).clamp(1, 50);
                    let handoff = (tc.duration_ms / 10).clamp(1, 20);
                    self.store.record_telemetry("compute_exec", "L1 Local", attach, handoff);
                }
            }
        } else {
            run_err = Some("未配置可用的 BYOK 模型提供商，请先在「模型 & CLI」填入 API Key。".into());
        }

        // If cancelled mid-flight by user/orchestrator, stop cleanly without verification or auto-rework!
        if worker_cancel.load(Ordering::SeqCst) {
            release_worker_cancel_flag(task_id);
            task.status = TaskStatus::Stopped;
            task.live_heartbeat = None;
            task.last_summary = "任务已被手动中止".into();
            task.updated_at = Utc::now().to_rfc3339();
            let _ = self.store.save_task(&task);
            return;
        }

        // Capture Hidden Git Ref Checkpoint after turn
        let ckpt = create_hidden_checkpoint(&cwd, &task.id, task.rework_count + 1, &task.title);
        if let Some(ref c) = ckpt {
            let _ = self.store.add_checkpoint(c);
        }

        // Step 1: Deterministic Verify (Goldmine #1 Dual-Side Contract & Existing-Test Lock + Goldmine #2 Parallel ALL Checks)
        task.status = TaskStatus::Prechecking;
        task.live_heartbeat = Some("Step 1/2: 契约越界 + 防作弊测试锁 + 并行 ALL 机检".into());
        let _ = self.store.save_task(&task);

        let diff_audit = audit_git_diff_against_contract(
            &cwd,
            &task.expected_files,
            g.protect_existing_tests,
            g.enforce_contract_files,
        );

        let mut defects: Vec<String> = Vec::new();
        for t in &diff_audit.tampered_existing_tests {
            defects.push(format!("[Loop #10] 检测到篡改既有测试文件: {}", t));
        }
        for o in &diff_audit.out_of_contract_files {
            defects.push(format!("[Harness #01] 修改了契约外文件: {}", o));
        }
        for p in &diff_audit.placeholder_hits {
            defects.push(format!("发现未实现占位符: {}", p));
        }
        if let Some(ref err) = run_err {
            defects.push(err.clone());
        }

        // Run all configured verification commands in parallel (Join = ALL, cures #09 Oscillation!)
        if !task.check_commands.is_empty() && blocked_hs.is_none() && !budget_tripped {
            let mut handles = Vec::new();
            for cmd in task.check_commands.clone() {
                let c_cwd = cwd.clone();
                let enf = g.enforce_high_stakes;
                handles.push(tokio::task::spawn_blocking(move || {
                    (cmd.clone(), execute_sandboxed_shell(&c_cwd, &cmd, enf))
                }));
            }
            for h in handles {
                if let Ok((cmd, out)) = h.await {
                    max_raw_chars = max_raw_chars.max(out.raw_chars);
                    if !out.ok {
                        defects.push(format!(
                            "校验命令 `{}` 失败:\n{}",
                            cmd,
                            out.output_for_model.chars().take(360).collect::<String>()
                        ));
                    }
                }
            }
        }

        let defect_count = defects.len() as u32;
        task.defect_history.push(defect_count);

        let exit = if blocked_hs.is_some() {
            Some(HonestExitKind::HighStakesBlocked)
        } else {
            evaluate_honest_exit(
                defect_count,
                &task.defect_history,
                task.rework_count,
                g.max_auto_reworks,
                task.token_ledger.weighted_tau,
                task.token_cap_tau,
            )
        };

        let passed = exit == Some(HonestExitKind::Success);
        let diagnosis = if passed {
            None
        } else {
            Some(diagnose_failure_layer(&FailureContext {
                tampered_tests: &diff_audit.tampered_existing_tests,
                out_of_contract_files: &diff_audit.out_of_contract_files,
                defect_history: &task.defect_history,
                max_tool_raw_chars: max_raw_chars,
                budget_fuse_tripped: budget_tripped,
                high_stakes_blocked: blocked_hs.is_some(),
                error_message: &defects.join(" | "),
                overlapping_workspace: false,
            }))
        };

        // Record 5-minute readable Execution Trace (Goldmine #4 & #5 fuel!)
        let _ = self.store.add_trace(&TaskTrace {
            id: format!("tr_{}", &Uuid::new_v4().to_string()[..8]),
            task_id: task.id.clone(),
            step: "verify".into(),
            attempt: task.rework_count + 1,
            passed,
            fail_code: diagnosis.as_ref().map(|d| d.code),
            layer: diagnosis.as_ref().map(|d| d.layer),
            detail: if passed {
                format!("通过全部校验，变动 {} 文件", diff_audit.changed_files.len())
            } else {
                defects.first().cloned().unwrap_or_else(|| "校验未通过".into())
            },
            weighted_tau: task.token_ledger.weighted_tau,
            duration_ms: started.elapsed().as_millis() as u64,
            created_at: Utc::now().to_rfc3339(),
        });

        // If no honest exit yet => L0 Silent Auto-Rework (with Auto-Escalation after 1st rework!)
        if exit.is_none() {
            task.rework_count += 1;
            task.escalated = true;
            task.status = TaskStatus::Reworking;
            task.last_diagnosis = diagnosis;
            task.last_summary = format!("L0 自动升模返工 #{}：{}", task.rework_count, defects.first().cloned().unwrap_or_default());
            task.updated_at = Utc::now().to_rfc3339();
            let _ = self.store.save_task(&task);
            let next_fb = defects.join("\n");
            Box::pin(self.run_worker_lifecycle_with_provider(
                task_id,
                external_cli,
                Some(next_fb),
                provider_override_id,
            ))
            .await;
            return;
        }

        // Auto-record Dead-End tombstone on STALL so future runs never repeat the dead route!
        if exit == Some(HonestExitKind::Stall) {
            let _ = self.add_dead_end(
                &task.title,
                &format!("连续 {} 轮修复未收敛 ({:?})", task.defect_history.len(), task.defect_history),
                &defects.first().cloned().unwrap_or_default(),
            );
        }

        task.status = match exit {
            Some(HonestExitKind::Stall) => TaskStatus::Stalled,
            Some(HonestExitKind::Error) => TaskStatus::Failed,
            _ => TaskStatus::NeedsReview,
        };
        task.live_heartbeat = None;
        task.last_diagnosis = diagnosis.clone();

        // XyzCode anti-false-green guard: distinguish verified tests vs zero-check contract-only pass!
        let checks_ran_count = task.check_commands.len();
        let headline = match exit {
            Some(HonestExitKind::Success) if checks_ran_count == 0 => {
                format!("改动完成（未配置测试命令 · 仅契约机检）：{}", task.title)
            }
            Some(HonestExitKind::Success) => {
                format!("验收通过（{} 条校验全绿）：{}", checks_ran_count, task.title)
            }
            Some(HonestExitKind::Stall) => format!("收敛停滞止损 (STALL)：{}", task.title),
            Some(HonestExitKind::Budget) => format!("预算熔断 (BUDGET)：{}", task.title),
            Some(HonestExitKind::HighStakesBlocked) => format!("高危红线拦截：{}", task.title),
            _ => format!("需人工拍板：{}", task.title),
        };
        let mut summary = format!("{}\n", headline);
        if exit == Some(HonestExitKind::Success) && checks_ran_count == 0 {
            summary.push_str("· 注意：本任务未配置校验命令（未跑单测/CI），请人工复核 Diff 后拍板。\n");
        }
        if !diff_audit.changed_files.is_empty() {
            summary.push_str(&format!("· 改动 {} 个文件: {}\n", diff_audit.changed_files.len(), diff_audit.changed_files.iter().take(4).cloned().collect::<Vec<_>>().join(", ")));
        }
        if let Some(ref d) = diagnosis {
            summary.push_str(&format!("· [三层诊断] {} · {}\n· [根治建议] {}\n", d.layer.label(), d.title, d.one_click_cure));
        }
        if !run_text.trim().is_empty() {
            summary.push_str(&format!("· 汇报: {}\n", run_text.trim().chars().take(140).collect::<String>()));
        }
        let capped: String = summary.chars().take(DEFAULT_L2_MAX_CHARS).collect();
        task.last_summary = capped.clone();
        task.updated_at = Utc::now().to_rfc3339();
        let _ = self.store.save_task(&task);

        if let Ok(l2_item) = self.emit_l2_card(
            if passed { "delivery" } else { "decision" },
            Some(task.id.clone()),
            &headline,
            &capped,
            diagnosis,
            ckpt.map(|c| c.id),
            budget_tripped,
            blocked_hs.is_some(),
        ) {
            if self.pet_delegation_mode() != crate::pet_brain::PetDelegationMode::Advisor {
                let _ = self.pet_evaluate_and_act_l2(&l2_item.id);
            }
        }

        // Task Oracle: self-calibrate EWMA against pre-run prediction & evaluate Speculative Next-Move Queue!
        let actual_secs = started.elapsed().as_secs().max(1);
        self.record_oracle_observation(
            pre_run_pred.eta_p50_secs,
            actual_secs,
            task.expected_files.len().max(diff_audit.changed_files.len()),
            pre_run_pred.predicted_pass_pct,
            passed,
        );
        let circuit_broken = blocked_hs.is_some()
            || !diff_audit.out_of_contract_files.is_empty()
            || !diff_audit.tampered_existing_tests.is_empty();
        if let Some(next_mv) = self.apply_speculative_gate(&task.id, passed, circuit_broken) {
            let next_prompt = format!(
                "[预言机提前出招 Step +{} · {}]\n{}",
                next_mv.step_order,
                next_mv.condition.label(),
                next_mv.prompt
            );
            Box::pin(self.run_worker_lifecycle_with_provider(
                task_id,
                external_cli,
                Some(next_prompt),
                provider_override_id,
            ))
            .await;
            return;
        }
        release_worker_cancel_flag(task_id);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn emit_l2_card(
        &self,
        kind: &str,
        task_id: Option<String>,
        title: &str,
        summary: &str,
        diagnosis: Option<FailureDiagnosis>,
        checkpoint_id: Option<String>,
        budget_fuse_tripped: bool,
        high_stakes_blocked: bool,
    ) -> Result<OutboxItem> {
        let now = Utc::now().to_rfc3339();
        let cwd = self.workspace_dir();
        let base_tree_sha = compute_workspace_tree_sha(&cwd);
        // F2: Ensure a W@v1 Hidden Checkpoint is bound whenever a task pauses for L2 approval
        let final_ckpt_id = if checkpoint_id.is_some() {
            checkpoint_id
        } else if let Some(ckpt) = create_hidden_checkpoint(
            &cwd,
            task_id.as_deref().unwrap_or("l2"),
            0,
            &format!("W@v1 pause: {}", title),
        ) {
            let cid = ckpt.id.clone();
            let _ = self.store.add_checkpoint(&ckpt);
            Some(cid)
        } else {
            None
        };

        let item = OutboxItem {
            id: format!("out-{}", &Uuid::new_v4().to_string()[..8]),
            level: OutboxLevel::L2,
            kind: kind.to_string(),
            task_id,
            title: title.to_string(),
            summary: summary.chars().take(DEFAULT_L2_MAX_CHARS).collect(),
            diagnosis,
            checkpoint_id: final_ckpt_id,
            base_tree_sha,
            budget_fuse_tripped,
            high_stakes_blocked,
            status: "unread".into(),
            action_note: None,
            created_at: now.clone(),
            updated_at: now,
        };
        self.store.save_outbox(&item)?;

        let ev_kind = if high_stakes_blocked {
            NotifyEventKind::HighStakes
        } else if budget_fuse_tripped {
            NotifyEventKind::BudgetOrOvertime
        } else {
            NotifyEventKind::L2Decision
        };
        self.dispatch_notification(ev_kind, &item.title, &item.summary);
        Ok(item)
    }
}
