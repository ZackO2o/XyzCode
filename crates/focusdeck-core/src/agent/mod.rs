//! Dual-Mode Pure-Rust Agent Engine (Modularized per engineering-baseline):
//! 1. `cli_drivers`: External CLI discovery/safe execution + provider connectivity & model listing
//! 2. `http_sse`:    Cancellable TTFB/SSE streaming + multi-provider tool call delta merger
//! 3. `tool_dispatch`: Argument normalization, role/desktop guards & `spawn_blocking` tool execution
//! 4. `mod`:         Lean BYOK ReAct orchestration loop & unified `AgentTurnState`

mod cli_drivers;
mod http_sse;
mod tool_dispatch;

pub use cli_drivers::{
    detect_env_provider_keys, discover_cli_drivers, discover_cli_drivers_with_custom,
    fetch_provider_models, normalize_openai_base_url, run_custom_cli_agent, run_external_cli,
    test_provider_connectivity,
};

use crate::secrets_vault::SecretsVault;
use crate::store::FocusStore;
use crate::tools::{workspace_tool_schemas, ImageAttachment};
use crate::types::{
    compute_weighted_tau, ArtifactRef, PlanStep, ProviderConfig, TokenLedger, ToolCallRecord,
    TurnMetrics,
};
use cli_drivers::shared_agent_http_client;
use http_sse::{consume_response_stream, is_cancelled, send_with_retry_and_cancel};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::time::Instant;
use tool_dispatch::{dispatch_single_tool, prepare_tool_calls, PreparedToolCall, ToolDispatchSignal};
use uuid::Uuid;

pub struct ByokRequest {
    pub provider: ProviderConfig,
    pub model: String,
    pub reasoning_effort: Option<String>,
    pub cwd: std::path::PathBuf,
    pub system_prompt: String,
    pub history: Vec<(String, String)>, // (role, content)
    pub user_images: Vec<ImageAttachment>,
    pub read_only: bool,
    pub allow_shell: bool,
    pub allow_dispatch: bool,
    pub enforce_guardrails: bool,
    pub protect_existing_tests: bool,
    /// When true (`PermissionLevel::FullAccess`), FS tools may read/write paths outside `cwd` (still respecting Vault privacy fence).
    pub allow_outside_workspace: bool,
    pub max_steps: usize,
    pub token_cap_tau: u64,
    /// Optional mid-flight Steer queue drained safely between tool rounds without aborting!
    pub steer_queue: Option<Arc<Mutex<Vec<String>>>>,
    /// Optional encrypted secrets vault for static least-privilege `$XYZ_SECRET_*` Shell injection.
    pub vault: Option<Arc<Mutex<SecretsVault>>>,
    /// Optional per-session mounted capability packs (`use_pack` / `drop_pack`).
    pub mounted_packs: Option<Arc<Mutex<BTreeSet<String>>>>,
    /// Live indicator for visible Desktop-Control Takeover Banner + emergency pause flag.
    pub desktop_active: Option<Arc<AtomicBool>>,
    pub desktop_paused: Option<Arc<AtomicBool>>,
    /// P1-5: Optional hard file-glob write restriction enforced by active Role Mode (e.g. Architect -> `*.md`).
    pub write_globs: Vec<String>,
    /// P0-1: Optional store reference for outbound `mcp_call` & `use_pack("mcp:<id>")`.
    pub mcp_store: Option<Arc<FocusStore>>,
    /// v2.1: Instant stream & tool-loop abort flag (explicit UI Stop button).
    pub cancel_flag: Option<Arc<AtomicBool>>,
    /// v2.1: Optional live reasoning stream sink (`delta/reasoning_content`) for XyzCode Thinking Drawer!
    pub reasoning_sink: Option<Arc<Mutex<String>>>,
    /// v2.2 XyzCode Output: Live streaming tool-call feed (running -> done in real time!).
    pub live_tool_calls: Option<Arc<Mutex<Vec<ToolCallRecord>>>>,
    /// v2.2 XyzCode Output: Live execution checklist updated by `update_steps`.
    pub live_steps: Option<Arc<Mutex<Vec<PlanStep>>>>,
}

#[derive(Debug, Clone)]
pub struct DispatchToolCall {
    pub title: String,
    pub prompt: String,
    pub acceptance_criteria: String,
    pub expected_files: Vec<String>,
}

pub struct ByokResult {
    pub ok: bool,
    pub content: String,
    pub reasoning_summary: Option<String>,
    pub cancelled: bool,
    pub tool_calls: Vec<ToolCallRecord>,
    pub plan_steps: Vec<PlanStep>,
    pub artifacts: Vec<ArtifactRef>,
    pub turn_metrics: TurnMetrics,
    pub dispatches: Vec<DispatchToolCall>,
    pub usage: TokenLedger,
    pub blocked_high_stakes: Option<String>,
    pub budget_fuse_tripped: bool,
    pub max_raw_tool_chars: usize,
    pub aci_chars_saved: u64,
    pub error: Option<String>,
}

impl ByokResult {
    fn failed(err: String) -> Self {
        AgentTurnState::new().finish(false, false, false, None, false, Some(err), None)
    }
}

/// Sanitizes an LLM-proposed artifact filename into a guaranteed-safe `.md` basename
/// (blocks path traversal `..`, slashes, hidden dotfiles, and pure non-ASCII empties).
pub fn sanitize_artifact_filename(raw_name: &str) -> String {
    let stripped = raw_name.trim().trim_end_matches(".md").trim_end_matches(".MD");
    let cleaned: String = stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '-' || c == '_');
    let base = if trimmed.is_empty() {
        format!("artifact_{}", &Uuid::new_v4().to_string()[..8])
    } else {
        trimmed.chars().take(64).collect()
    };
    format!("{}.md", base)
}

struct AgentTurnState {
    pub turn_started: Instant,
    pub tool_records: Vec<ToolCallRecord>,
    pub failure_streak: crate::hybrid_review::ToolFailureStreak,
    pub plan_steps: Vec<PlanStep>,
    pub artifacts: Vec<ArtifactRef>,
    pub dispatches: Vec<DispatchToolCall>,
    pub usage: TokenLedger,
    pub final_text: String,
    pub final_reasoning: String,
    pub max_raw_tool_chars: usize,
    pub aci_chars_saved: u64,
}

impl AgentTurnState {
    fn new() -> Self {
        Self {
            turn_started: Instant::now(),
            tool_records: Vec::new(),
            failure_streak: crate::hybrid_review::ToolFailureStreak::default(),
            plan_steps: Vec::new(),
            artifacts: Vec::new(),
            dispatches: Vec::new(),
            usage: TokenLedger::default(),
            final_text: String::new(),
            final_reasoning: String::new(),
            max_raw_tool_chars: 0,
            aci_chars_saved: 0,
        }
    }

    fn sync_and_push_record(
        &mut self,
        live_tool_calls: Option<&Arc<Mutex<Vec<ToolCallRecord>>>>,
        rec: ToolCallRecord,
    ) {
        if let Some(ltc) = live_tool_calls {
            if let Ok(mut list) = ltc.lock() {
                if let Some(slot) = list.iter_mut().rev().find(|x| x.id == rec.id) {
                    *slot = rec.clone();
                } else {
                    list.push(rec.clone());
                }
            }
        }
        self.tool_records.push(rec);
    }

    fn record_tool(
        &mut self,
        live_tool_calls: Option<&Arc<Mutex<Vec<ToolCallRecord>>>>,
        messages: &mut Vec<Value>,
        rec: ToolCallRecord,
        tool_reply: String,
    ) {
        let tc_id = rec.id.clone();
        self.sync_and_push_record(live_tool_calls, rec);
        messages.push(json!({ "role": "tool", "tool_call_id": tc_id, "content": tool_reply }));
    }

    fn record_blocked(
        &mut self,
        live_tool_calls: Option<&Arc<Mutex<Vec<ToolCallRecord>>>>,
        messages: &mut Vec<Value>,
        tc: &PreparedToolCall,
        args_summary: &str,
        result_summary: &str,
        reply: &str,
    ) {
        self.record_tool(
            live_tool_calls,
            messages,
            ToolCallRecord {
                id: tc.id.clone(),
                name: tc.name.clone(),
                args_summary: args_summary.into(),
                result_summary: result_summary.into(),
                status: "blocked".into(),
                duration_ms: 0,
                raw_output_chars: 0,
                compressed_chars: 0,
            },
            reply.into(),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        self,
        ok: bool,
        cancelled: bool,
        hit_step_limit: bool,
        blocked_high_stakes: Option<String>,
        budget_fuse_tripped: bool,
        error: Option<String>,
        override_content: Option<String>,
    ) -> ByokResult {
        let metrics = TurnMetrics {
            weighted_tau: self.usage.weighted_tau,
            prompt_tokens: self.usage.uncached_input + self.usage.cache_read,
            cached_tokens: self.usage.cache_read,
            completion_tokens: self.usage.output,
            duration_ms: self.turn_started.elapsed().as_millis() as u64,
            hit_step_limit,
        };
        ByokResult {
            ok,
            content: override_content.unwrap_or(self.final_text),
            reasoning_summary: (!self.final_reasoning.trim().is_empty()).then_some(self.final_reasoning),
            cancelled,
            tool_calls: self.tool_records,
            plan_steps: self.plan_steps,
            artifacts: self.artifacts,
            turn_metrics: metrics,
            dispatches: self.dispatches,
            usage: self.usage,
            blocked_high_stakes,
            budget_fuse_tripped,
            max_raw_tool_chars: self.max_raw_tool_chars,
            aci_chars_saved: self.aci_chars_saved,
            error,
        }
    }

    fn finish_cancelled(self) -> ByokResult {
        let content = if self.final_text.is_empty() {
            "已手动停止生成。".into()
        } else {
            format!("{}\n\n[已由用户手动停止生成]", self.final_text)
        };
        self.finish(true, true, false, None, false, None, Some(content))
    }
}

fn build_initial_messages(req: &ByokRequest) -> Vec<Value> {
    let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": req.system_prompt })];
    let last_user_idx = req.history.iter().rposition(|(r, _)| r == "user");
    for (idx, (r, c)) in req.history.iter().enumerate() {
        if Some(idx) == last_user_idx && !req.user_images.is_empty() {
            let mut parts = vec![json!({ "type": "text", "text": c })];
            for img in &req.user_images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": img.data_uri }
                }));
            }
            messages.push(json!({ "role": r, "content": parts }));
        } else {
            messages.push(json!({ "role": r, "content": c }));
        }
    }
    messages
}

fn append_post_tool_messages<FBeat>(
    req: &ByokRequest,
    messages: &mut Vec<Value>,
    pending_vision_images: Vec<(String, ImageAttachment)>,
    on_heartbeat: &mut FBeat,
) where
    FBeat: FnMut(&str),
{
    if !pending_vision_images.is_empty() {
        let tool_names: Vec<String> = pending_vision_images.iter().map(|(n, _)| n.clone()).collect();
        let mut parts = vec![json!({
            "type": "text",
            "text": format!("[视觉工具 {} 返回图像，请直接基于以下画面内容进行分析]", tool_names.join(", "))
        })];
        for (_, img) in pending_vision_images {
            parts.push(json!({ "type": "image_url", "image_url": { "url": img.data_uri } }));
        }
        messages.push(json!({ "role": "user", "content": parts }));
    }

    if let Some(ref sq) = req.steer_queue {
        let drained: Vec<String> = sq.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        if !drained.is_empty() {
            let steer_block = format!(
                "[用户中途插话纠偏 (Enter-Steer) — 请在不丢弃已完成进度的前提下立即按以下最新指令调整后续动作]\n{}",
                drained
                    .iter()
                    .enumerate()
                    .map(|(i, s)| format!("{}. {}", i + 1, s))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            on_heartbeat("收到中途纠偏 (Steer)，正在调整方向…");
            messages.push(json!({ "role": "user", "content": steer_block }));
        }
    }
}

pub async fn run_byok_agent<FDelta, FBeat>(
    req: ByokRequest,
    mut on_delta: FDelta,
    mut on_heartbeat: FBeat,
) -> ByokResult
where
    FDelta: FnMut(&str),
    FBeat: FnMut(&str),
{
    let client = match shared_agent_http_client() {
        Ok(c) => c,
        Err(e) => return ByokResult::failed(e),
    };
    let tools = workspace_tool_schemas(req.read_only, req.allow_shell, req.allow_dispatch);
    let mut messages = build_initial_messages(&req);
    let mut state = AgentTurnState::new();
    let endpoint = format!("{}/chat/completions", normalize_openai_base_url(&req.provider.base_url));
    let max_steps = req.max_steps.clamp(1, 60);

    for step in 0..max_steps {
        if is_cancelled(req.cancel_flag.as_ref()) {
            return state.finish_cancelled();
        }
        on_heartbeat(&format!("推理中 ({} · Step {})", req.model, step + 1));

        let mut body = json!({
            "model": req.model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true }
        });
        if let Some(ref eff) = req.reasoning_effort {
            if !eff.trim().is_empty() {
                body["reasoning_effort"] = json!(eff.trim());
            }
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools);
            body["tool_choice"] = json!("auto");
        }

        let resp = match send_with_retry_and_cancel(
            client,
            &endpoint,
            &req.provider.api_key,
            &mut body,
            req.cancel_flag.as_ref(),
            &mut on_heartbeat,
        )
        .await
        {
            Ok(Some(r)) => r,
            Ok(None) => return state.finish_cancelled(),
            Err(e) => return state.finish(false, false, false, None, false, Some(e), None),
        };

        let mut step_out = consume_response_stream(
            resp,
            &req.model,
            step,
            req.cancel_flag.as_ref(),
            req.reasoning_sink.as_ref(),
            &mut state.final_reasoning,
            &mut on_delta,
            &mut on_heartbeat,
        )
        .await;

        if !step_out.turn_text.is_empty() {
            if !state.final_text.is_empty() {
                state.final_text.push_str("\n\n");
            }
            state.final_text.push_str(&step_out.turn_text);
        }
        if step_out.cancelled || is_cancelled(req.cancel_flag.as_ref()) {
            return state.finish_cancelled();
        }
        if let Some(err) = step_out.stream_error {
            return state.finish(false, false, false, None, false, Some(err), None);
        }

        if step_out.prompt_tokens == 0 && step_out.completion_tokens == 0 {
            step_out.prompt_tokens = 250;
            step_out.completion_tokens = (step_out.turn_text.len() as u64 / 3).max(20);
        }
        state.usage.uncached_input += step_out.prompt_tokens.saturating_sub(step_out.cached_tokens);
        state.usage.cache_read += step_out.cached_tokens;
        state.usage.output += step_out.completion_tokens;
        state.usage.weighted_tau =
            compute_weighted_tau(state.usage.uncached_input, state.usage.cache_read, state.usage.output);
        state.usage.requests += 1;

        if req.token_cap_tau > 0 && state.usage.weighted_tau >= req.token_cap_tau {
            return state.finish(false, false, false, None, true, Some("触发单任务 Token 保险丝熔断".into()), None);
        }

        let prepared = prepare_tool_calls(step_out.tool_calls);
        if prepared.is_empty() {
            let content = if state.final_text.is_empty() { "已完成。".into() } else { state.final_text.clone() };
            return state.finish(true, false, false, None, false, None, Some(content));
        }

        let mut assistant_msg = json!({
            "role": "assistant",
            "content": step_out.turn_text,
            "tool_calls": prepared.iter().map(|c| json!({
                "id": c.id,
                "type": "function",
                "function": { "name": c.name, "arguments": c.normalized_args_json }
            })).collect::<Vec<_>>()
        });
        if !step_out.turn_reasoning.is_empty() {
            assistant_msg["reasoning_content"] = json!(step_out.turn_reasoning);
        }
        messages.push(assistant_msg);

        let mut pending_vision_images = Vec::new();
        for tc in &prepared {
            if is_cancelled(req.cancel_flag.as_ref()) {
                return state.finish_cancelled();
            }
            if let ToolDispatchSignal::BlockedHighStakes(blocked) = dispatch_single_tool(
                &req,
                tc,
                &mut state,
                &mut messages,
                &mut pending_vision_images,
                &mut on_heartbeat,
            )
            .await
            {
                return state.finish(false, false, false, Some(blocked), false, Some("高危红线拦截".into()), None);
            }
        }
        append_post_tool_messages(&req, &mut messages, pending_vision_images, &mut on_heartbeat);
    }

    let limit_content = if state.final_text.is_empty() {
        format!("> [!NOTE] 已达当前步数上限（{} 步），点击下方「▸ 继续」可无缝接着推进剩余步骤。", max_steps)
    } else {
        format!("{}\n\n> [!NOTE] 已达当前步数上限（{} 步），点击下方「▸ 继续」可无缝接着推进剩余步骤。", state.final_text, max_steps)
    };
    state.finish(true, false, true, None, false, None, Some(limit_content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cli_drivers::{resolve_npm_cmd_node_target, validate_batch_safe_args};
    use http_sse::{merge_tool_call_delta, process_sse_data_line, RawToolAcc};
    use std::collections::BTreeMap;

    #[test]
    fn test_sse_parallel_indexless_object_args_and_error_event() {
        let mut acc: BTreeMap<usize, RawToolAcc> = BTreeMap::new();
        // Gemini / Ollama parallel tool calls omitting `index`, with Object arguments!
        let c1 = json!({"id":"call_a","function":{"name":"read_file","arguments":{"path":"a.rs"}}});
        let c2 = json!({"id":"call_b","function":{"name":"read_file","arguments":{"path":"b.rs"}}});
        merge_tool_call_delta(&mut acc, &c1, 0);
        merge_tool_call_delta(&mut acc, &c2, 1);
        assert_eq!(acc.len(), 2, "indexless calls with distinct ids must NOT collide at slot 0");
        assert_eq!(acc[&0].name, "read_file");
        assert_eq!(acc[&0].arguments, r#"{"path":"a.rs"}"#);
        assert_eq!(acc[&1].name, "read_file");
        assert_eq!(acc[&1].arguments, r#"{"path":"b.rs"}"#);

        // Repeated full name across chunks must NOT produce "read_fileread_file"
        let c3 = json!({"index":0,"id":"call_a","function":{"name":"read_file","arguments":""}});
        merge_tool_call_delta(&mut acc, &c3, 0);
        assert_eq!(acc[&0].name, "read_file");

        // Mid-stream SSE error payload must be caught (not swallowed as "已完成。")
        let mut fr = String::new();
        let mut tr = String::new();
        let mut tt = String::new();
        let (mut pt, mut ct, mut cpt) = (0, 0, 0);
        let err = process_sse_data_line(
            r#"data: {"error":{"message":"rate_limit_exceeded"}}"#,
            "m",
            0,
            None,
            &mut fr,
            &mut tr,
            &mut tt,
            &mut acc,
            &mut pt,
            &mut ct,
            &mut cpt,
            &mut |_| {},
            &mut |_| {},
        );
        assert!(err.unwrap_or_default().contains("rate_limit_exceeded"));
    }

    #[test]
    fn test_prepare_tool_calls_normalizes_empty_and_flags_corrupt_json() {
        let prepared = prepare_tool_calls(vec![
            RawToolAcc { id: "1".into(), name: "list_windows".into(), arguments: "".into() },
            RawToolAcc { id: "2".into(), name: "write_file".into(), arguments: r#"{"path":"a.rs","content":"trunc"#.into() },
        ]);
        assert_eq!(prepared[0].normalized_args_json, "{}");
        assert!(!prepared[0].parse_failed);
        assert_eq!(prepared[1].normalized_args_json, "{}");
        assert!(prepared[1].parse_failed);
    }

    #[test]
    fn test_windows_batch_safety_and_npm_shim_resolution() {
        assert!(validate_batch_safe_args(&["-p", "hello & calc.exe"]).is_err());
        assert!(validate_batch_safe_args(&["-p", "line1\nline2"]).is_err());
        assert!(validate_batch_safe_args(&["-p", "fix login bug"]).is_ok());

        let tmp = std::env::temp_dir().join(format!("xyz_shim_t_{}", Uuid::new_v4()));
        let js_dir = tmp.join("node_modules").join("demo");
        std::fs::create_dir_all(&js_dir).unwrap();
        let js = js_dir.join("cli.js");
        std::fs::write(&js, "console.log('ok');").unwrap();
        let shim = tmp.join("demo.cmd");
        std::fs::write(&shim, "@ECHO off\r\n\"%_prog%\"  \"%dp0%\\node_modules\\demo\\cli.js\" %*\r\n").unwrap();
        let resolved = resolve_npm_cmd_node_target(&shim).expect("should resolve npm shim");
        assert_eq!(resolved.1, js);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
