//! Floating Modals: Dispatch Worker, New Git Worktree, `Ctrl+P` Spotlight Command Palette & Digest.

use crate::state::{CompanionHallTab, FocusDeckApp, LeftPaneMode, MainTab};
use crate::theme::Palette;
use crate::widgets::{
    btn_accent, btn_ghost, btn_primary, btn_primary_kbd, btn_secondary, hairline_divider,
    pill_badge, rich_markdown_block, studio_multiline_input, studio_text_input, Tone,
};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Vec2};
use focusdeck_core::companion::FloatingPetMode;
use focusdeck_core::git::{create_github_pr, create_named_worktree};
use focusdeck_core::oracle::{format_eta_range, OracleRiskLevel};
use focusdeck_core::types::{ComputeProfile, ComputeSpec, InteractionMode, COORDINATOR_SESSION_ID};
use std::sync::Arc;

/// Unified Apple/Linear floating sheet frame with concentric 14px corners & ambient backdrop shadow.
pub(crate) fn modal_sheet_frame(p: &Palette) -> Frame {
    Frame::NONE
        .fill(p.canvas)
        .corner_radius(CornerRadius::same(14))
        .shadow(egui::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: if p.is_dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 150)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 34)
            },
        })
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .inner_margin(Margin::same(16))
}

impl FocusDeckApp {
    pub(crate) fn render_dispatch_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_dispatch_modal = false;
            return;
        }
        egui::Window::new("dispatch_worker_sheet")
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_sheet_frame(p))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("+ 派发后台隔离 Worker 任务").color(p.fg).strong().size(15.0));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if btn_ghost(ui, p, "×").clicked() {
                            self.show_dispatch_modal = false;
                        }
                    });
                });
                ui.add_space(6.0);
                hairline_divider(ui, p);
                ui.add_space(8.0);
                let form_max_h = (ctx.screen_rect().height() - 180.0).clamp(240.0, 520.0);
                egui::ScrollArea::vertical()
                    .id_salt("xyz_dispatch_modal_scroll")
                    .max_height(form_max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.label(RichText::new("任务标题").color(p.fg_muted).size(11.8));
                studio_text_input(ui, p, &mut self.d_title, "20 字以内简短目标", false, f32::INFINITY);
                ui.add_space(6.0);
                ui.label(RichText::new("无损任务说明（自动注入职业红线 + 70/30 账本 + Dead-End 墓碑）").color(p.fg_muted).size(11.8));
                studio_multiline_input(ui, p, &mut self.d_prompt, "描述清晰目标与约束...", 3);
                // Quick-inject from Context Bank directly into background Worker dispatch!
                let top_bank = self.orch.search_bank_entries("", 4);
                if !top_bank.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("从上下文银行注入:").color(p.fg_subtle).size(10.8));
                        for b in top_bank {
                            if btn_ghost(ui, p, &format!("#{}", b.shortcut))
                                .on_hover_text(&b.content)
                                .clicked()
                            {
                                if let Some(w) = self.orch.withdraw_bank_entry(&b.id) {
                                    if !self.d_prompt.trim().is_empty() {
                                        self.d_prompt.push('\n');
                                    }
                                    self.d_prompt.push_str(&w.content);
                                }
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                ui.label(RichText::new("验收标准 / 允许修改文件 / 并行 ALL 校验命令").color(p.fg_muted).size(11.8));
                studio_text_input(ui, p, &mut self.d_criteria, "验收标准", false, f32::INFINITY);
                ui.add_space(4.0);
                studio_text_input(ui, p, &mut self.d_files, "允许修改文件（逗号分隔）", false, f32::INFINITY);
                ui.add_space(4.0);
                studio_text_input(ui, p, &mut self.d_checks, "并行 ALL 校验命令（如 cargo test, cargo clippy）", false, f32::INFINITY);
                ui.add_space(8.0);
                // F3: Explicit ComputeProfile Selector in Dispatch Modal
                ui.label(RichText::new("显式算力附着档位（杜绝隐式猜路由）").color(p.fg_muted).size(11.8));
                ui.horizontal_wrapped(|ui| {
                    for prof in [
                        ComputeProfile::FsDirect,
                        ComputeProfile::LocalShell,
                        ComputeProfile::IsolatedWorktree,
                        ComputeProfile::RemoteSshGpu,
                    ] {
                        let active = self.d_compute_profile == prof;
                        let r = if active { btn_primary(ui, p, prof.short_tag()) } else { btn_secondary(ui, p, prof.short_tag()) };
                        if r.clicked() {
                            self.d_compute_profile = prof;
                        }
                    }
                });
                if self.d_compute_profile == ComputeProfile::RemoteSshGpu {
                    ui.add_space(4.0);
                    studio_text_input(ui, p, &mut self.d_remote_target, "远端 SSH/GPU 目标（如 ubuntu@gpu-box）", false, f32::INFINITY);
                    ui.add_space(4.0);
                    studio_text_input(ui, p, &mut self.d_ssh_jump_host, "可选 SSH ProxyJump 跳板机（如 bastion@jump.corp.com）", false, f32::INFINITY);
                }
                // Live 0-Token Embedded Pre-Flight Task Oracle Forecast!
                if !self.d_prompt.trim().is_empty() {
                    let f_list: Vec<String> = self.d_files.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    let c_list: Vec<String> = self.d_checks.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    let pred = self.orch.predict_draft_oracle(&self.d_prompt, &f_list, &c_list, self.d_compute_profile);
                    let r_tone = match pred.risk_level {
                        OracleRiskLevel::Low => Tone::Success,
                        OracleRiskLevel::Medium => Tone::Warning,
                        OracleRiskLevel::High => Tone::Danger,
                    };
                    ui.add_space(8.0);
                    Frame::NONE
                        .fill(p.card_elevated)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                pill_badge(ui, p, "预言机 0-Token", Tone::Brand);
                                pill_badge(ui, p, &format!("ETA {}", format_eta_range(pred.eta_p50_secs, pred.eta_p90_secs)), Tone::Neutral);
                                pill_badge(ui, p, &format!("通过率 {}% · {}", pred.predicted_pass_pct, pred.risk_level.label()), r_tone);
                                pill_badge(ui, p, &format!("~{:.1}k τ", pred.expected_tau as f64 / 1000.0), Tone::Neutral);
                            });
                            if let Some(reason) = pred.risk_reasons.first() {
                                ui.add_space(3.0);
                                ui.label(RichText::new(reason).color(p.fg_muted).size(10.8));
                            }
                        });
                }
                ui.add_space(10.0);
                // P1-7: Multi-Model Parallel Arena Racing Toggle (2 Isolated Worktrees Side-by-Side!)
                let all_provs = self.orch.store.list_providers();
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.d_arena_mode, "双模型赛马 Arena (双 Worktree 并发实现对比)");
                });
                if self.d_arena_mode {
                    ui.add_space(4.0);
                    if all_provs.is_empty() {
                        ui.label(RichText::new("请先在「模型 & CLI」配置至少 1 个 BYOK 模型后再发起赛马。").color(p.warning_fg).size(11.0));
                    } else {
                        if self.d_arena_prov_a.is_empty() {
                            self.d_arena_prov_a = all_provs[0].id.clone();
                        }
                        if self.d_arena_prov_b.is_empty() {
                            self.d_arena_prov_b = all_provs.get(1).unwrap_or(&all_provs[0]).id.clone();
                        }
                        let lbl_a = all_provs.iter().find(|x| x.id == self.d_arena_prov_a).map(|x| format!("{} · {}", x.name, x.default_model)).unwrap_or_else(|| "模型 A".into());
                        let lbl_b = all_provs.iter().find(|x| x.id == self.d_arena_prov_b).map(|x| format!("{} · {}", x.name, x.default_model)).unwrap_or_else(|| "模型 B".into());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("槽位 A:").color(p.fg_muted).size(11.2));
                            egui::ComboBox::from_id_salt("arena_prov_a_combo")
                                .width(165.0)
                                .selected_text(RichText::new(lbl_a).size(11.2))
                                .show_ui(ui, |ui| {
                                    for pr in &all_provs {
                                        ui.selectable_value(&mut self.d_arena_prov_a, pr.id.clone(), format!("{} · {}", pr.name, pr.default_model));
                                    }
                                });
                            ui.label(RichText::new("VS  槽位 B:").color(p.fg_muted).size(11.2));
                            egui::ComboBox::from_id_salt("arena_prov_b_combo")
                                .width(165.0)
                                .selected_text(RichText::new(lbl_b).size(11.2))
                                .show_ui(ui, |ui| {
                                    for pr in &all_provs {
                                        ui.selectable_value(&mut self.d_arena_prov_b, pr.id.clone(), format!("{} · {}", pr.name, pr.default_model));
                                    }
                                });
                        });
                    }
                }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.d_flagship, "强制旗舰模型");
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let ready = !self.d_title.trim().is_empty() && !self.d_prompt.trim().is_empty();
                        let submit_lbl = if self.d_arena_mode { "发起双模型赛马" } else { "立即派发" };
                        if btn_primary_kbd(ui, p, submit_lbl, None, ready).clicked() && ready {
                            let files: Vec<String> = self.d_files.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                            let checks: Vec<String> = self.d_checks.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                            let _guard = self.rt.enter();
                            if self.d_arena_mode {
                                match self.orch.launch_arena_race(
                                    &self.d_title,
                                    &self.d_prompt,
                                    &self.d_criteria,
                                    files,
                                    checks,
                                    &self.d_arena_prov_a,
                                    &self.d_arena_prov_b,
                                ) {
                                    Ok(race) => {
                                        self.set_toast(format!(
                                            "⚔️ 已在双隔离 Worktree 启动赛马「{}」({} vs {})！",
                                            race.title, race.contender_a.model_label, race.contender_b.model_label
                                        ));
                                        self.d_title.clear();
                                        self.d_prompt.clear();
                                        self.show_dispatch_modal = false;
                                        self.tab = MainTab::Cockpit;
                                    }
                                    Err(e) => self.set_toast(format!("启动赛马失败: {}", e)),
                                }
                            } else {
                                let cli = if self.selected_cli.is_empty() { None } else { Some(self.selected_cli.clone()) };
                                let spec = ComputeSpec {
                                    profile: self.d_compute_profile,
                                    remote_target: if self.d_remote_target.trim().is_empty() { None } else { Some(self.d_remote_target.trim().to_string()) },
                                    ssh_jump_host: if self.d_ssh_jump_host.trim().is_empty() { None } else { Some(self.d_ssh_jump_host.trim().to_string()) },
                                    gpu_required: self.d_compute_profile == ComputeProfile::RemoteSshGpu,
                                };
                                match self.orch.dispatch_task_with_compute(&self.d_title, &self.d_prompt, &self.d_criteria, files, checks, self.d_flagship, cli, spec, None) {
                                    Ok(t) => {
                                        self.set_toast(format!("已派发后台隔离 Worker「{}」(#{})", t.title, t.id));
                                        self.d_title.clear();
                                        self.d_prompt.clear();
                                        self.show_dispatch_modal = false;
                                    }
                                    Err(e) => self.set_toast(format!("派单失败: {}", e)),
                                }
                            }
                        }
                        if btn_secondary(ui, p, "取消").clicked() {
                            self.show_dispatch_modal = false;
                        }
                    });
                });
            });
    }

    pub(crate) fn render_worktree_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_worktree_modal = false;
            return;
        }
        egui::Window::new("new_worktree_sheet")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(450.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(modal_sheet_frame(p))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("+ 新建隔离 Git Worktree 分支").color(p.fg).strong().size(14.8));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if btn_ghost(ui, p, "×").clicked() {
                            self.show_worktree_modal = false;
                        }
                    });
                });
                ui.add_space(6.0);
                hairline_divider(ui, p);
                ui.add_space(8.0);
                ui.label(RichText::new("新分支名（将在隔离工作树目录创建）").color(p.fg_muted).size(11.8));
                studio_text_input(ui, p, &mut self.wt_branch_name, "例如：feat/auth-refactor", false, f32::INFINITY);
                ui.add_space(8.0);
                ui.label(RichText::new("可选 Setup 脚本（创建后自动执行，如 cargo fetch / npm ci）").color(p.fg_muted).size(11.8));
                studio_text_input(ui, p, &mut self.wt_setup_cmd, "留空则直接切入新分支", false, f32::INFINITY);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let ready = !self.wt_branch_name.trim().is_empty();
                        if btn_primary_kbd(ui, p, "创建并切入", None, ready).clicked() && ready {
                            let b = std::mem::take(&mut self.wt_branch_name);
                            let sc = std::mem::take(&mut self.wt_setup_cmd);
                            let reset_flag = Arc::clone(&self.bg_workspace_reset_needed);
                            self.show_worktree_modal = false;
                            self.spawn_bg_io(
                                ctx,
                                Some(format!("正在后台创建并初始化 Worktree「{}」...", b.trim())),
                                false,
                                move |orch| {
                                    let sc_opt = if sc.trim().is_empty() { None } else { Some(sc.as_str()) };
                                    Some(match create_named_worktree(&orch.workspace_dir(), &b, None, sc_opt) {
                                        Ok((wt, setup_msg)) => {
                                            let _ = orch.set_workspace_dir(std::path::Path::new(&wt.worktree_path));
                                            reset_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                                            let extra = setup_msg.map(|m| format!(" · {}", m)).unwrap_or_default();
                                            format!("已创建并切入 Worktree「{}」{}", wt.branch, extra)
                                        }
                                        Err(e) => format!("创建 Worktree 失败: {}", e),
                                    })
                                },
                            );
                        }
                        if btn_secondary(ui, p, "取消").clicked() {
                            self.show_worktree_modal = false;
                        }
                    });
                });
            });
    }

    /// XyzCode Floating Keyboard Command Palette (`Ctrl+P`) with dim scrim & keycap pills.
    pub(crate) fn render_command_palette(&mut self, ctx: &egui::Context, p: &Palette) {
        // Full-window translucent scrim backdrop (click outside to close!)
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("xyz_cmd_palette_scrim"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                let scrim = if p.is_dark {
                    Color32::from_rgba_unmultiplied(0, 0, 0, 128)
                } else {
                    Color32::from_rgba_unmultiplied(15, 23, 42, 64)
                };
                ui.painter().rect_filled(rect, CornerRadius::ZERO, scrim);
                if resp.clicked() {
                    self.show_cmd_palette = false;
                }
            });

        egui::Window::new("XyzCode Quick Command Palette")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .min_width(490.0)
            .max_width(490.0)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 76.0))
            .frame(
                Frame::NONE
                    .fill(p.card)
                    .corner_radius(CornerRadius::same(14))
                    .shadow(egui::Shadow {
                        offset: [0, 14],
                        blur: 36,
                        spread: 0,
                        color: if p.is_dark {
                            Color32::from_rgba_unmultiplied(0, 0, 0, 170)
                        } else {
                            Color32::from_rgba_unmultiplied(15, 23, 42, 42)
                        },
                    })
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let resp = studio_text_input(
                        ui,
                        p,
                        &mut self.cmd_palette_query,
                        "输入中文、英文或拼音首字母（如 pb 拍板 / key 模型 / sp 职业 / hb 汇报）...",
                        false,
                        (ui.available_width() - 48.0).max(200.0),
                    );
                    if self.cmd_palette_just_opened {
                        resp.request_focus();
                        self.cmd_palette_just_opened = false;
                    }
                    if btn_ghost(ui, p, "Esc").clicked() {
                        self.show_cmd_palette = false;
                    }
                });
                ui.add_space(8.0);
                hairline_divider(ui, p);
                ui.add_space(6.0);

                let q = self.cmd_palette_query.trim().to_lowercase();
                // (id, label, tag, pinyin_initials_and_aliases)
                let all_commands: Vec<(&str, &str, &str, &str)> = vec![
                    ("open_cockpit", "打开专注拍板台与任务预言机", "Ctrl 2", "pb pbt zzpb l2 approve cockpit"),
                    ("dispatch", "派发后台隔离 Worker 任务", "Ctrl K", "pf rw pfrw worker task"),
                    ("export_report_md", "导出纯净交付汇报稿 (Markdown)", "REPORT", "hb bg dc dchb report export md"),
                    ("export_report_html", "导出精美独立汇报稿 (HTML)", "HTML", "hb bg dc html report export"),
                    ("open_arena", "发起双模型同题赛马 Arena（双 Worktree 并发对比）", "/arena", "sm arena race"),
                    ("gen_pr", "生成结构化 AI PR 摘要 / 一键调用 gh 提 PR", "/pr", "pr gh pull"),
                    ("open_repomap", "生成并预览纯 Rust 零依赖 RepoMap 仓库代码骨架", "/repomap", "gj repomap map"),
                    ("scan_rules", "扫描仓库原生规则 (AGENTS.md / .cursorrules / Glob)", "/rules", "gz rules"),
                    ("toggle_side", "开关零污染临时旁白抽屉 (/side)", "/side", "pw side btw"),
                    ("new_part", "开启新对话分节（保留 FTS5 原文与 70/30 记忆）", "/new-part", "fj xfj newpart"),
                    ("cycle_float_pet", "切换右下角悬浮电子宠物（桌面悬浮 ↔ 窗内 ↔ 关闭）", "FLOAT", "xf cw dan pet float"),
                    ("new_worktree", "新建隔离 Git Worktree 分支（支持 Setup 脚本）", "+ 分支", "fz wt worktree branch"),
                    ("toggle_term", "切换左侧窗格：对话 Chat ↔ 原生终端", "Ctrl J", "zd term terminal"),
                    ("toggle_diff", "展开 / 收起 All Changes 语法着色 Diff 分屏", "Ctrl \\", "fp diff changes"),
                    ("toggle_sidebar", "展开 / 收起左侧 Agents & Projects 边栏", "Ctrl B", "cbl sidebar"),
                    ("fork_latest", "F1 原子分叉当前 Turn + 隔离 Worktree", "/fork", "fh fc fork"),
                    ("flat_gc", "F5 执行隐式检查点扁平 GC 瘦身", "/gc", "gc jcd checkpoint"),
                    ("soft_compact", "执行 0.6E 热缓软压（FTS5 原文永存）", "/compact", "ry ys compact"),
                    ("l5_evolve", "运行 L5 护栏自进化分析", "/evolve", "l5 jh evolve"),
                    ("digest", "生成零 Token 工作日报", "/digest", "rb digest"),
                    ("wrapped_report", "生成 /wrapped 专注与省 Token 复盘战报", "/wrapped", "zb wrapped report"),
                    ("open_scratch", "新建无项目临时草稿区 (Scratch Mode)", "/scratch", "cg scratch draft"),
                    ("run_snapshot", "SnapShots 截取当前前台窗口与上下文", "Ctrl+Shift+S", "jc snapshot screen"),
                    ("audit_hooks", "体检仓库本地 Git Push Hook（防供应链投毒）", "/hooks", "gz hook audit"),
                    ("open_mobile_pwa", "打开手机远程拍板 PWA 与配对码", "/mobile", "sj mobile remote pwa"),
                    ("check_update", "检查并下载 XyzCode 自动更新 (SHA-256 校验)", "/update", "gx sj update upgrade version"),
                    ("export_settings", "导出无密便携配置 (settings.json)", "JSON", "pz settings dotfiles"),
                    ("toggle_mode", "切换模式：常驻管家 K≥3 ↔ 单线直聊 K=1", "/mode", "gj zl ms mode steward"),
                    ("open_appearance", "切换语言与 5 套精选配色（简/繁/EN/日/韩）", "LANG", "yy lang theme ps color appearance"),
                    ("open_first_run", "重新打开首次引导向导（语言 · 配色 · 场景）", "SETUP", "yd guide setup onboarding"),
                    ("toggle_theme", "切换明暗主题：晴空瓷白 ↔ 星夜冰川（含双主题徽标）", "/theme", "zt ma theme dark light"),
                    ("open_workers", "打开后台隔离任务池", "Ctrl 7", "rwc ht workers"),
                    ("open_goldmines", "打开质量与安全体检", "AUDIT", "tj zl audit"),
                    ("open_bank", "打开上下文银行 · 快捷输入与提纯", "Ctrl 3", "yh sxw bank"),
                    ("open_brain", "打开长期记忆认识论大脑", "/brain", "dn jy brain memory"),
                    ("open_workflows", "打开职业场景与自定义工作流", "Ctrl 8", "gzl zy workflow"),
                    ("open_intent", "打开全职业读心启动台「你想做什么？」（含 AI 视频）", "/intent", "sp ai zy dx intent video"),
                    ("open_review", "运行混合精准审阅与行为影响简报", "/review", "sy review"),
                    ("open_notify", "打开消息提醒中心（站内箱 · 免打扰 · 14 渠道）", "Ctrl 4", "tx tz notify"),
                    ("open_github_radar", "打开 GitHub PR/Issue 智能防漏雷达", "RADAR", "gh ld github radar"),
                    ("open_providers", "打开模型与本机 CLI 配置", "Ctrl 5", "mx key api cli ollama provider"),
                    ("open_plugins", "打开全生态插件市场（兼容 MCP / plugin.json / SKILL.md / VSIX）", "Ctrl 6", "cj sc plugin market"),
                    ("open_vocab", "打开当前职业行家积木与参考辞典（组件/条款/镜头/参考系）", "/vocab", "hj jm cd vocab"),
                    ("open_lenses", "打开 9 大思维法与个人复利手册", "/lens", "sw fl lens"),
                    ("lens_first_principles", "启用思维透镜：第一性原理（复现找根因）", "/第一性", "dyx first"),
                    ("lens_feynman", "启用思维透镜：费曼学习法（大白话讲透）", "/费曼", "fm feynman"),
                    ("lens_occams_razor", "启用思维透镜：奥卡姆剃刀（精简去冗余）", "/奥卡姆", "akm occam"),
                    ("wellness_break", "起身活动一下（重置专注计时 + 宠物暖心 XP）", "REST", "xx hd rest break"),
                    ("wellness_open", "打开贴心作息与健康守护设置", "CARE", "jk zx care wellness"),
                    ("open_gateway", "打开安全保险箱 · 能力包 · 本地网关与远端配对", "Ctrl 9", "aq wg mcp gateway"),
                    ("open_pet", "打开典藏数码蛋孵化殿与宠物伙伴", "PET", "cw dan egg pet"),
                    ("open_pet_metaverse", "进入数码蛋元宇宙广场（漫游 · 建造 · 讨伐 · 串门）", "META", "yyz meta"),
                    ("open_pet_dex", "浏览全部 240 种宠物图鉴", "DEX", "tj dex"),
                    ("open_pet_studio", "打开工坊软装、随身配饰与盲盒礼盒", "DECOR", "gf ps decor"),
                    ("open_pet_pasture", "打开 3 宠牧场、抛球解压、小黄鸭排错与技能", "PASTURE", "mc xhy pasture"),
                    ("open_pet_recipes", "打开 12 条奇遇配方与离线联展分享", "JOGRESS", "pf qy jogress"),
                    ("hatch_pet", "破壳孵化当前数码蛋", "HATCH", "fh pk hatch"),
                ];

                let filtered: Vec<(&str, &str, &str)> = all_commands
                    .into_iter()
                    .filter(|(id, label, tag, aliases)| {
                        q.is_empty()
                            || label.to_lowercase().contains(&q)
                            || tag.to_lowercase().contains(&q)
                            || id.contains(&q)
                            || aliases.split_whitespace().any(|a| a.starts_with(&q) || a.contains(&q))
                    })
                    .map(|(id, label, tag, _)| (id, label, tag))
                    .collect();

                if !filtered.is_empty() {
                    if self.cmd_palette_idx >= filtered.len() {
                        self.cmd_palette_idx = 0;
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                        self.cmd_palette_idx = (self.cmd_palette_idx + 1) % filtered.len();
                    }
                    if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                        self.cmd_palette_idx = if self.cmd_palette_idx == 0 {
                            filtered.len() - 1
                        } else {
                            self.cmd_palette_idx - 1
                        };
                    }
                }

                let mut triggered: Option<&str> = None;
                if !filtered.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                    triggered = Some(filtered[self.cmd_palette_idx].0);
                }
                let nav_moved = ctx.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp));

                egui::ScrollArea::vertical()
                    .id_salt("xyzcode_cmd_palette_scroll")
                    .max_height(382.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (idx, (id, label, tag)) in filtered.iter().enumerate() {
                            let is_sel = idx == self.cmd_palette_idx;
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                            if is_sel && nav_moved {
                                resp.scroll_to_me(None);
                            }
                            if resp.hovered() {
                                self.cmd_palette_idx = idx;
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if ui.is_rect_visible(rect) {
                                let pnt = ui.painter();
                                if is_sel || resp.hovered() {
                                    pnt.rect_filled(rect, CornerRadius::same(7), p.card_selected);
                                }
                                pnt.text(
                                    egui::pos2(rect.left() + 10.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    *label,
                                    egui::FontId::proportional(12.4),
                                    p.fg,
                                );
                                let tag_g = pnt.layout_no_wrap(
                                    (*tag).to_string(),
                                    egui::FontId::monospace(10.0),
                                    if is_sel { p.fg } else { p.fg_subtle },
                                );
                                let cap_w = tag_g.size().x + 10.0;
                                let cap_rect = egui::Rect::from_min_size(
                                    egui::pos2(rect.right() - cap_w - 8.0, rect.center().y - 9.0),
                                    Vec2::new(cap_w, 18.0),
                                );
                                pnt.rect_filled(cap_rect, CornerRadius::same(5), p.input_bg);
                                pnt.rect_stroke(cap_rect, CornerRadius::same(5), Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
                                pnt.galley(
                                    egui::pos2(cap_rect.center().x - tag_g.size().x / 2.0, cap_rect.center().y - tag_g.size().y / 2.0),
                                    tag_g,
                                    if is_sel { p.fg } else { p.fg_subtle },
                                );
                            }
                            if resp.clicked() {
                                triggered = Some(*id);
                            }
                        }
                    });
                ui.add_space(6.0);
                hairline_divider(ui, p);
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("↑↓ 选择 · Enter 执行 · Esc 关闭").color(p.fg_subtle).size(10.6));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("共 {} 条指令", filtered.len())).color(p.fg_subtle).size(10.6));
                    });
                });

                if let Some(cmd) = triggered {
                    self.show_cmd_palette = false;
                    match cmd {
                        "dispatch" => self.show_dispatch_modal = true,
                        "export_report_md" => match self.orch.export_clean_executive_report(None, false) {
                            Ok(path) => {
                                ctx.copy_text(path.display().to_string());
                                self.set_toast(format!("已导出 Markdown 汇报稿（路径已复制）：{}", path.display()));
                            }
                            Err(e) => self.set_toast(e),
                        },
                        "export_report_html" => match self.orch.export_clean_executive_report(None, true) {
                            Ok(path) => {
                                ctx.copy_text(path.display().to_string());
                                self.set_toast(format!("已导出独立 HTML 汇报稿（路径已复制）：{}", path.display()));
                            }
                            Err(e) => self.set_toast(e),
                        },
                        "toggle_side" => {
                            self.tab = MainTab::Chat;
                            self.show_side_drawer = !self.show_side_drawer;
                        }
                        "new_part" => match self.orch.start_new_conversation_part(None) {
                            Ok(_) => {
                                self.dropped_doc_names.clear();
                                self.set_toast("已开启新分节 (/new-part)，长期记忆与 FTS5 完整保留");
                            }
                            Err(e) => self.set_toast(format!("新分节失败: {}", e)),
                        },
                        "cycle_float_pet" => {
                            let cur = self.orch.companion_state().floating_mode;
                            let next = match cur {
                                FloatingPetMode::DesktopCorner => FloatingPetMode::WindowCorner,
                                FloatingPetMode::WindowCorner => FloatingPetMode::Off,
                                FloatingPetMode::Off => FloatingPetMode::DesktopCorner,
                            };
                            let _ = self.orch.set_floating_pet_mode(next);
                            self.set_toast(format!("悬浮电子宠物已切换为：{}", next.label_zh()));
                        }
                        "new_worktree" => self.show_worktree_modal = true,
                        "export_settings" => match self.orch.export_portable_settings(None) {
                            Ok(path) => self.set_toast(format!("已导出无密配置: {}", path.display())),
                            Err(e) => self.set_toast(format!("导出失败: {}", e)),
                        },
                        "open_notify" => {
                            self.tab = MainTab::Notify;
                            self.notify_show_github = false;
                        }
                        "open_github_radar" => {
                            self.tab = MainTab::Notify;
                            self.notify_show_github = true;
                        }
                        "open_appearance" => {
                            self.show_appearance_popover = true;
                        }
                        "open_first_run" => {
                            self.show_first_run_setup = true;
                        }
                        "open_providers" => self.tab = MainTab::Providers,
                        "wrapped_report" => {
                            self.digest_modal = Some(self.orch.build_wrapped_report());
                        }
                        "open_scratch" => {
                            let _ = self.try_run_slash_command("/scratch", ctx);
                        }
                        "run_snapshot" => {
                            let _ = self.try_run_slash_command("/snapshot", ctx);
                        }
                        "audit_hooks" => {
                            let _ = self.try_run_slash_command("/hooks", ctx);
                        }
                        "open_mobile_pwa" => {
                            self.tab = MainTab::Gateway;
                            self.set_toast("在「六、远端加密配对审批桥」复制手机远程拍板 PWA 链接");
                        }
                        "check_update" => {
                            self.show_update_modal = true;
                            self.trigger_update_check_async(ctx, false);
                        }
                        "open_workers" => self.tab = MainTab::Workers,
                        "open_workflows" => self.tab = MainTab::Workflows,
                        "open_intent" => self.show_intent_launchpad = true,
                        "open_review" => {
                            let snap = self.orch.run_hybrid_workspace_review();
                            self.tab = MainTab::Chat;
                            self.split_diff_open = true;
                            self.show_hybrid_review_pane = true;
                            self.latest_review_snap = Some(snap);
                        }
                        "open_bank" => {
                            self.tab = MainTab::Bank;
                            self.bank_show_epistemic = false;
                            self.bank_show_lenses = false;
                        }
                        "open_brain" => {
                            self.tab = MainTab::Bank;
                            self.bank_show_epistemic = true;
                            self.bank_show_lenses = false;
                        }
                        "open_vocab" => {
                            self.tab = MainTab::Chat;
                            self.close_all_composer_popovers();
                            self.show_composer_vocab = true;
                        }
                        "open_lenses" => {
                            self.tab = MainTab::Bank;
                            self.bank_show_lenses = true;
                            self.bank_show_epistemic = false;
                        }
                        "lens_first_principles" => {
                            let _ = self.orch.set_turn_cognitive_lens(Some("first_principles"));
                            self.set_toast("已启用本轮思维透镜：第一性原理（复现找根因）");
                        }
                        "lens_feynman" => {
                            let _ = self.orch.set_turn_cognitive_lens(Some("feynman"));
                            self.set_toast("已启用本轮思维透镜：费曼学习法（大白话讲透）");
                        }
                        "lens_occams_razor" => {
                            let _ = self.orch.set_turn_cognitive_lens(Some("occams_razor"));
                            self.set_toast("已启用本轮思维透镜：奥卡姆剃刀（精简去冗余）");
                        }
                        "wellness_break" => {
                            let msg = self.orch.take_wellness_break();
                            self.set_toast(msg);
                        }
                        "wellness_open" => {
                            self.tab = MainTab::Notify;
                            self.notify_show_github = false;
                            crate::widgets::set_collapsible_sections_open(ctx, &["xyz_ntf_wellness"], true);
                        }
                        "open_gateway" => self.tab = MainTab::Gateway,
                        "open_plugins" => self.tab = MainTab::Plugins,
                        "open_pet" => {
                            self.companion_hall_tab = CompanionHallTab::Partner;
                            if self.orch.companion_state().adopted {
                                self.show_companion_hall = true;
                            } else {
                                self.show_companion_adopt = true;
                            }
                        }
                        "open_pet_metaverse" => {
                            self.companion_hall_tab = CompanionHallTab::Metaverse;
                            self.show_companion_hall = true;
                        }
                        "open_pet_dex" => {
                            self.companion_hall_tab = CompanionHallTab::Dex240;
                            self.show_companion_hall = true;
                        }
                        "open_pet_studio" => {
                            self.companion_hall_tab = CompanionHallTab::StudioDecor;
                            self.show_companion_hall = true;
                        }
                        "open_pet_pasture" => {
                            self.companion_hall_tab = CompanionHallTab::PastureSkills;
                            self.show_companion_hall = true;
                        }
                        "open_pet_recipes" => {
                            self.companion_hall_tab = CompanionHallTab::RecipesJogress;
                            self.show_companion_hall = true;
                        }
                        "hatch_pet" => match self.orch.hatch_companion_egg(true) {
                            Ok(sp) => {
                                self.companion_hall_tab = CompanionHallTab::Partner;
                                self.show_companion_hall = true;
                                self.set_toast(format!("破壳成功！诞生了 #{:03}「{}」", sp.id, sp.name));
                            }
                            Err(e) => self.set_toast(e),
                        },
                        "toggle_term" => {
                            self.tab = MainTab::Chat;
                            self.left_pane_mode = if self.left_pane_mode == LeftPaneMode::Chat {
                                LeftPaneMode::Terminal
                            } else {
                                LeftPaneMode::Chat
                            };
                        }
                        "toggle_diff" => {
                            self.tab = MainTab::Chat;
                            self.split_diff_open = !self.split_diff_open;
                            self.save_ui_prefs();
                        }
                        "toggle_sidebar" => {
                            self.sidebar_open = !self.sidebar_open;
                            self.save_ui_prefs();
                        }
                        "fork_latest" => {
                            let turn = self.orch.store.next_turn(COORDINATOR_SESSION_ID).saturating_sub(1).max(1);
                            match self.orch.atomic_fork_at_turn(turn) {
                                Ok(r) => {
                                    self.set_toast(r.summary);
                                    self.refresh_workspace_views();
                                }
                                Err(e) => self.set_toast(e),
                            }
                        }
                        "flat_gc" => {
                            let r = self.orch.run_checkpoint_flat_gc(12, true);
                            self.set_toast(r.summary);
                        }
                        "soft_compact" => {
                            let n = self.orch.store.soft_compact(COORDINATOR_SESSION_ID, 10);
                            self.set_toast(format!("0.6E 软压完成：折叠 {} 条早期消息", n));
                        }
                        "l5_evolve" => match self.orch.trigger_l5_evolution() {
                            Some(prop) => self.set_toast(format!("已生成 L5 提案「{}」", prop.title)),
                            None => self.set_toast("当前护栏处于健康状态"),
                        },
                        "digest" => self.digest_modal = Some(self.orch.generate_zero_token_digest()),
                        "toggle_mode" => {
                            let next = if self.orch.mode() == InteractionMode::Steward {
                                InteractionMode::Direct
                            } else {
                                InteractionMode::Steward
                            };
                            let _ = self.orch.set_mode(next);
                            self.set_toast(format!("已切换模式：{:?}", next));
                        }
                        "toggle_theme" => self.toggle_theme(ctx),
                        "open_cockpit" => self.tab = MainTab::Cockpit,
                        "open_goldmines" => self.tab = MainTab::Goldmines,
                        "open_arena" => {
                            self.d_arena_mode = true;
                            self.show_dispatch_modal = true;
                        }
                        "gen_pr" => {
                            self.pr_draft_modal = Some(self.orch.generate_workspace_pr_draft());
                        }
                        "open_repomap" => {
                            self.repo_map_modal = Some(self.orch.build_workspace_repo_map());
                        }
                        "scan_rules" => {
                            self.rules_report = self.orch.evaluate_workspace_rules(&[]);
                            self.tab = MainTab::Gateway;
                            self.set_toast(format!("已扫描仓库规则：命中 {} / {}", self.rules_report.active_count, self.rules_report.discovered.len()));
                        }
                        _ => {}
                    }
                }
            });
    }

    pub(crate) fn render_digest_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if let Some(md) = self.digest_modal.clone() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.digest_modal = None;
                return;
            }
            egui::Window::new("零 Token 工作日报")
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .default_width(580.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(modal_sheet_frame(p))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("零 Token 工作日报").color(p.fg).strong().size(15.0));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "×").on_hover_text("关闭 (Esc)").clicked() {
                                self.digest_modal = None;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    hairline_divider(ui, p);
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        rich_markdown_block(ui, p, &md);
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if btn_primary(ui, p, "复制 Markdown").clicked() {
                            ctx.copy_text(md.clone());
                            self.set_toast("已复制日报 Markdown 到剪贴板");
                        }
                        if btn_secondary(ui, p, "关闭").clicked() {
                            self.digest_modal = None;
                        }
                    });
                });
        }
    }

    /// P0-3: Structured AI Diff Review & 1-Click PR Markdown / `gh pr create` Sheet.
    pub(crate) fn render_pr_draft_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if let Some(mut draft) = self.pr_draft_modal.clone() {
            let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            egui::Window::new("pr_draft_sheet")
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .default_width(580.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(modal_sheet_frame(p))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("一键 PR 摘要与提交 (P0-3)").color(p.fg).strong().size(15.0));
                        pill_badge(ui, p, &format!("{} · {} 文件 (+{} -{})", draft.branch, draft.changed_files, draft.additions, draft.deletions), Tone::Brand);
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "×").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    hairline_divider(ui, p);
                    ui.add_space(8.0);
                    ui.label(RichText::new("PR 标题").color(p.fg_muted).size(11.4));
                    studio_text_input(ui, p, &mut draft.title, "PR 标题", false, f32::INFINITY);
                    ui.add_space(6.0);
                    ui.label(RichText::new("PR 正文（含改动清单 + 验证成本证据）").color(p.fg_muted).size(11.4));
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut draft.body_markdown)
                                .desired_rows(12)
                                .desired_width(f32::INFINITY)
                                .font(egui::FontId::monospace(11.2)),
                        );
                    });
                    ui.add_space(10.0);
                    let push_hooks = if self.orch.permission_level() != focusdeck_core::types::PermissionLevel::FullAccess {
                        self.orch.audit_git_push_hooks()
                    } else {
                        Vec::new()
                    };
                    if self.pr_hook_warn_open && !push_hooks.is_empty() {
                        Frame::NONE
                            .fill(p.warning_surface)
                            .corner_radius(CornerRadius::same(10))
                            .stroke(Stroke::new(1.0_f32, p.warning.gamma_multiply(0.55)))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("⚠ 防供应链投毒确认：检测到本地 Git Hook（推送时会自动执行）")
                                        .color(p.warning_fg)
                                        .strong()
                                        .size(11.6),
                                );
                                for hk in &push_hooks {
                                    ui.label(
                                        RichText::new(format!("• {} ({}) — {}", hk.hook_name, hk.path, hk.preview))
                                            .monospace()
                                            .color(p.fg_muted)
                                            .size(10.4),
                                    );
                                }
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    if btn_primary(ui, p, "我已核实钩子安全，继续创建 PR").clicked() {
                                        let pr_title = draft.title.clone();
                                        let pr_body = draft.body_markdown.clone();
                                        self.pr_hook_warn_open = false;
                                        close = true;
                                        self.spawn_bg_io(
                                            ctx,
                                            Some("正在后台调用 gh pr create 提交 PR...".into()),
                                            false,
                                            move |orch| {
                                                Some(match create_github_pr(&orch.workspace_dir(), &pr_title, &pr_body) {
                                                    Ok(url) => format!("PR 创建成功：{}", url),
                                                    Err(e) => e,
                                                })
                                            },
                                        );
                                    }
                                    if btn_ghost(ui, p, "取消").clicked() {
                                        self.pr_hook_warn_open = false;
                                    }
                                });
                            });
                        ui.add_space(8.0);
                    }
                    ui.horizontal(|ui| {
                        if btn_primary(ui, p, "复制 PR Markdown").clicked() {
                            ctx.copy_text(format!("# {}\n\n{}", draft.title, draft.body_markdown));
                            self.set_toast("已复制完整 PR 标题与正文到剪贴板");
                        }
                        if btn_secondary(ui, p, "调用 gh pr create").clicked() {
                            if !push_hooks.is_empty() {
                                self.pr_hook_warn_open = true;
                            } else {
                                let pr_title = draft.title.clone();
                                let pr_body = draft.body_markdown.clone();
                                close = true;
                                self.spawn_bg_io(
                                    ctx,
                                    Some("正在后台调用 gh pr create 提交 PR...".into()),
                                    false,
                                    move |orch| {
                                        Some(match create_github_pr(&orch.workspace_dir(), &pr_title, &pr_body) {
                                            Ok(url) => format!("PR 创建成功：{}", url),
                                            Err(e) => e,
                                        })
                                    },
                                );
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "关闭").clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if close {
                self.pr_draft_modal = None;
            } else {
                self.pr_draft_modal = Some(draft);
            }
        }
    }

    /// P2-8: Pure-Rust Zero-Dep Architectural RepoMap Preview Sheet.
    pub(crate) fn render_repo_map_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if let Some(rmap) = self.repo_map_modal.clone() {
            let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            egui::Window::new("repo_map_sheet")
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .default_width(600.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(modal_sheet_frame(p))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("纯 Rust RepoMap 代码骨架索引 (P2-8)").color(p.fg).strong().size(15.0));
                        pill_badge(ui, p, &format!("{} 文件 · {} 符号 · ~{} tok", rmap.files_included, rmap.symbols_extracted, rmap.estimated_tokens), Tone::Success);
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "×").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    hairline_divider(ui, p);
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        ui.label(RichText::new(&rmap.markdown).monospace().color(p.fg_muted).size(11.0));
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let attached = self.orch.repo_map_attached();
                        if btn_primary(ui, p, if attached { "已挂载到对话 ✓" } else { "挂载到后续对话" }).clicked() {
                            self.orch.set_repo_map_attached(!attached);
                            self.set_toast(if !attached { "已开启：后续对话自动附带 RepoMap 骨架" } else { "已取消自动附带 RepoMap" });
                        }
                        if btn_secondary(ui, p, "复制骨架").clicked() {
                            ctx.copy_text(rmap.markdown.clone());
                            self.set_toast("已复制 RepoMap 到剪贴板");
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "关闭").clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if close {
                self.repo_map_modal = None;
            }
        }
    }

    /// v3.0 XyzCode Interactive Artifact Reader + Paragraph Inline Commenting + Standalone HTML/Print Exporter.
    pub(crate) fn render_artifact_reader_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if let Some((title, rel_path, md)) = self.artifact_reader_modal.clone() {
            let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            egui::Window::new("agy_artifact_reader")
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .default_width(720.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(modal_sheet_frame(p))
                .show(ctx, |ui| {
                    let row_w = ui.available_width();
                    ui.horizontal(|ui| {
                        pill_badge(ui, p, "交互式文档产物", Tone::Brand);
                        ui.allocate_ui_with_layout(
                            Vec2::new((row_w - 150.0).max(120.0), 24.0),
                            egui::Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&title).color(p.fg).strong().size(15.0))
                                        .truncate(),
                                );
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "×").on_hover_text("关闭 (Esc)").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.label(
                        RichText::new(format!("{} · 点击任意段落可留行内批注，汇总后一键让 AI 精准精修", rel_path))
                            .color(p.fg_subtle)
                            .size(10.6),
                    );
                    ui.add_space(6.0);
                    hairline_divider(ui, p);
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .id_salt("agy_artifact_reader_scroll")
                        .max_height(370.0)
                        .show(ui, |ui| {
                            rich_markdown_block(ui, p, &md);
                            ui.add_space(8.0);
                            hairline_divider(ui, p);
                            ui.add_space(6.0);
                            ui.label(RichText::new("按段落快速留批注（Inline Comment）：").color(p.fg_muted).strong().size(11.2));
                            ui.add_space(4.0);
                            let paras: Vec<String> = md
                                .split("\n\n")
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .take(16)
                                .collect();
                            for (p_idx, para) in paras.iter().enumerate() {
                                let short: String = para.lines().next().unwrap_or(para).chars().take(54).collect();
                                let has_c = self.artifact_inline_comments.iter().any(|(i, _, _)| *i == p_idx);
                                ui.horizontal(|ui| {
                                    pill_badge(
                                        ui,
                                        p,
                                        &format!("P{}", p_idx + 1),
                                        if has_c { Tone::Warning } else { Tone::Neutral },
                                    );
                                    ui.label(RichText::new(&short).color(p.fg_muted).size(10.8));
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        if btn_ghost(ui, p, "+ 批注").clicked() {
                                            self.artifact_comment_target = Some((p_idx, short.clone()));
                                            self.artifact_comment_draft.clear();
                                        }
                                    });
                                });
                            }
                        });

                    if let Some((p_idx, quote)) = self.artifact_comment_target.clone() {
                        ui.add_space(6.0);
                        Frame::NONE
                            .fill(p.card_elevated)
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0_f32, p.accent))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("为第 {} 段添加批注：「{}」", p_idx + 1, quote))
                                        .color(p.fg)
                                        .strong()
                                        .size(11.0),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    studio_text_input(
                                        ui,
                                        p,
                                        &mut self.artifact_comment_draft,
                                        "输入精确修改意见（如：违约金上限改为 20% / 节奏加快）...",
                                        false,
                                        (ui.available_width() - 120.0).max(160.0),
                                    );
                                    if btn_accent(ui, p, "保存批注").clicked() && !self.artifact_comment_draft.trim().is_empty() {
                                        let note = std::mem::take(&mut self.artifact_comment_draft);
                                        self.artifact_inline_comments.push((p_idx, quote, note));
                                        self.artifact_comment_target = None;
                                    }
                                    if btn_ghost(ui, p, "取消").clicked() {
                                        self.artifact_comment_target = None;
                                    }
                                });
                            });
                    }

                    if !self.artifact_inline_comments.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            pill_badge(
                                ui,
                                p,
                                &format!("已暂存 {} 条段落批注", self.artifact_inline_comments.len()),
                                Tone::Warning,
                            );
                            if btn_accent(ui, p, "按全部批注批量精修").clicked() {
                                let list = std::mem::take(&mut self.artifact_inline_comments);
                                let summary = list
                                    .iter()
                                    .map(|(idx, q, note)| format!("- [第{}段 「{}」]: {}", idx + 1, q, note))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                self.redline_old_text = md.clone();
                                self.right_canvas_mode = focusdeck_core::professions::WorkspaceCanvasKind::RedlineDoc;
                                self.show_hybrid_review_pane = false;
                                self.split_diff_open = true;
                                self.tab = MainTab::Chat;
                                self.chat_input = format!(
                                    "[Artifact 批量段落批注精修 · {}]\n请严格基于以下批注输出修订新版，其余段落保持不变：\n{}",
                                    title, summary
                                );
                                close = true;
                                self.set_toast("已将全部批注带入主输入框，按 Enter 立即精修并自动对比红蓝线！");
                            }
                            if btn_ghost(ui, p, "清空批注").clicked() {
                                self.artifact_inline_comments.clear();
                            }
                        });
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if btn_primary(ui, p, "复制 Markdown").clicked() {
                            ctx.copy_text(md.clone());
                            self.set_toast("已复制文档 Markdown 到剪贴板");
                        }
                        if btn_accent(ui, p, "导出精美 HTML/PDF")
                            .on_hover_text("生成带专业排版的独立 HTML5 文档（浏览器按 Ctrl+P 一键存 PDF）")
                            .clicked()
                        {
                            match self.orch.export_artifact_as_html(&title, &md) {
                                Ok(out_p) => {
                                    let _ = focusdeck_core::tools::desktop::reveal_in_file_manager(std::path::Path::new(&out_p));
                                    self.set_toast(format!("已导出专业交付稿：{}", out_p));
                                }
                                Err(e) => self.set_toast(e),
                            }
                        }
                        if btn_secondary(ui, p, "载入红蓝对照").clicked() {
                            self.redline_old_text = md.clone();
                            self.right_canvas_mode = focusdeck_core::professions::WorkspaceCanvasKind::RedlineDoc;
                            self.show_hybrid_review_pane = false;
                            self.split_diff_open = true;
                            self.tab = MainTab::Chat;
                            close = true;
                            self.set_toast("已载入右侧 Redline 红蓝对照底稿");
                        }
                        if btn_ghost(ui, p, "定位文件").clicked() {
                            let full = self.orch.workspace_dir().join(&rel_path);
                            match focusdeck_core::tools::desktop::reveal_in_file_manager(&full) {
                                Ok(m) => self.set_toast(m),
                                Err(e) => self.set_toast(e),
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "关闭").clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if close {
                self.artifact_reader_modal = None;
                self.artifact_comment_target = None;
                self.artifact_comment_draft.clear();
                self.artifact_inline_comments.clear();
            }
        }
    }
}
