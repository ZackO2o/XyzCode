//! XyzCode Chat Message Stream: User Bubbles, Thinking Drawer, Plan Steps, Artifact Cards, File:Line Jump & Frosted Tool Micro-Cards.

use crate::state::{FocusDeckApp, InspectorTab};
use crate::theme::Palette;
use crate::widgets::{
    btn_accent, btn_ghost, btn_primary, btn_secondary, chrome_icon_action, chrome_user_bubble,
    chrome_worker_update_card, extract_file_line_refs, hairline_divider, paint_chrome_spinner,
    paint_shimmer_bar, pill_badge, rich_markdown_block, studio_text_input, NavIcon, Tone,
};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Vec2};
use focusdeck_core::context_bank::BankCategory;
use focusdeck_core::tools::desktop::reveal_in_file_manager;
use focusdeck_core::types::{ChatMessage, PlanStep, Task, TaskStatus};

impl FocusDeckApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_chat_message_stream(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
        is_busy: bool,
        msgs: &[ChatMessage],
        archived_hidden_count: usize,
        tasks: &[Task],
    ) {
        // Editorial centered hairline section separator for compacted/archived history turns
        if archived_hidden_count > 0 {
            ui.add_space(6.0);
            let hist_lbl = if self.show_archived_chat {
                format!("收起前序 {} 条历史", archived_hidden_count)
            } else {
                format!("已折叠 {} 条前序历史 · 点击展开", archived_hidden_count)
            };
            let avail_w = ui.available_width().max(120.0);
            let (row_r, _) = ui.allocate_exact_size(Vec2::new(avail_w, 22.0), Sense::hover());
            let mid_y = row_r.center().y;
            ui.painter().line_segment(
                [egui::pos2(row_r.left(), mid_y), egui::pos2(row_r.right(), mid_y)],
                Stroke::new(1.0_f32, p.divider),
            );
            let pill_w = 186.0_f32.min(avail_w - 24.0);
            let pill_r = egui::Rect::from_center_size(row_r.center(), Vec2::new(pill_w, 20.0));
            let resp = ui.interact(pill_r, ui.id().with("archived_hist_pill"), Sense::click());
            ui.painter().rect_filled(
                pill_r,
                CornerRadius::same(10),
                if resp.hovered() { p.hover_bg } else { p.canvas },
            );
            ui.painter().rect_stroke(
                pill_r,
                CornerRadius::same(10),
                Stroke::new(1.0_f32, p.border),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                pill_r.center(),
                egui::Align2::CENTER_CENTER,
                hist_lbl,
                egui::FontId::proportional(10.6),
                if resp.hovered() { p.fg } else { p.fg_subtle },
            );
            if resp.clicked() {
                self.show_archived_chat = !self.show_archived_chat;
            }
            ui.add_space(4.0);
        }

        // Borderless XyzCode Message Stream + XyzCode Collapsible Thinking Drawer + Expandable Tool Cards!
        for m in msgs {
            if m.role == "user" {
                if self.editing_user_msg_id.as_deref() == Some(m.id.as_str()) {
                    ui.push_id(&m.id, |ui| {
                        Frame::NONE
                            .fill(p.card)
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(1.2_f32, p.accent_border))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                studio_text_input(
                                    ui,
                                    p,
                                    &mut self.editing_user_msg_draft,
                                    "修改指令内容后点击重发...",
                                    false,
                                    ui.available_width(),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        let ready = !self.editing_user_msg_draft.trim().is_empty();
                                        if btn_primary(ui, p, "重发此轮").clicked() && ready && !is_busy {
                                            let next_prompt = std::mem::take(&mut self.editing_user_msg_draft);
                                            self.editing_user_msg_id = None;
                                            self.chat_scroll_pinned_bottom = true;
                                            self.send_chat_async(next_prompt, ctx);
                                        }
                                        if btn_secondary(ui, p, "取消").clicked() {
                                            self.editing_user_msg_id = None;
                                            self.editing_user_msg_draft.clear();
                                        }
                                    });
                                });
                            });
                    });
                } else {
                    chrome_user_bubble(ui, p, &m.content);
                    if !is_busy {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, p, "✎ 编辑重发")
                                    .on_hover_text("修改这条指令并重新发送")
                                    .clicked()
                                {
                                    self.editing_user_msg_id = Some(m.id.clone());
                                    self.editing_user_msg_draft = m.content.clone();
                                }
                            });
                        });
                    }
                }
                ui.add_space(10.0);
            } else {
                // Subtle Assistant Turn Identity Eyebrow (`● XyzCode · Model`)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 3.2, p.accent);
                    ui.label(RichText::new("XyzCode").color(p.fg).strong().size(11.6));
                    if let Some(ref ml) = m.model_label {
                        if !ml.trim().is_empty() {
                            ui.label(RichText::new(format!("· {}", ml)).color(p.fg_subtle).size(10.6));
                        }
                    }
                });
                ui.add_space(5.0);

                // XyzCode Collapsible Thinking Process Drawer (`reasoning_summary`)
                if let Some(ref think_txt) = m.reasoning_summary {
                    if !think_txt.trim().is_empty() {
                        let is_open = self.expanded_thinking_msgs.contains(&m.id);
                        let chars = think_txt.chars().count();
                        let caret = if is_open { "▾" } else { "▸" };
                        let drawer = Frame::NONE
                            .fill(p.card_elevated)
                            .corner_radius(CornerRadius::same(9))
                            .stroke(Stroke::new(1.0_f32, if is_open { p.accent_border } else { p.border }))
                            .inner_margin(Margin { left: 12, right: 10, top: 6, bottom: 6 })
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(format!("{} 思考过程 · {} 字", caret, chars))
                                                    .color(if is_open { p.fg } else { p.fg_muted })
                                                    .strong()
                                                    .size(11.0),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_text("点击展开/收起模型完整推理思考过程")
                                        .clicked()
                                    {
                                        if is_open {
                                            self.expanded_thinking_msgs.remove(&m.id);
                                        } else {
                                            self.expanded_thinking_msgs.insert(m.id.clone());
                                        }
                                    }
                                    if is_open {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(think_txt)
                                                .color(p.fg_subtle)
                                                .size(11.0),
                                        );
                                    }
                                });
                            });
                        let dr = drawer.response.rect;
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(dr.left() + 1.0, dr.top() + 5.0),
                                Vec2::new(2.5, (dr.height() - 10.0).max(8.0)),
                            ),
                            CornerRadius::same(2),
                            if is_open { p.accent } else { p.accent_border },
                        );
                        ui.add_space(6.0);
                    }
                }

                // XyzCode Persisted Plan Steps Checklist Card (when agent invoked `update_steps`)
                if !m.plan_steps.is_empty() {
                    render_plan_steps_card(ui, p, &m.plan_steps, false);
                    ui.add_space(6.0);
                }

                ui.push_id(&m.id, |ui| {
                    rich_markdown_block(ui, p, &m.content);
                });

                // v3.0 Phase 2 Lawyer Statute Citation Grounding Badges (1-click /side web verification!)
                let legal_cites = self.orch.scan_reply_legal_citations(&m.content);
                if !legal_cites.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 3.0);
                        pill_badge(ui, p, "待核实法条", Tone::Warning);
                        for cite in legal_cites.iter().take(3) {
                            if btn_ghost(ui, p, &format!("核查 {}", cite))
                                .on_hover_text("在 /side 旁白窗口一键联网核验该法条现行有效条文，杜绝 AI 编造法条")
                                .clicked()
                            {
                                self.show_side_drawer = true;
                                self.ask_side_async(
                                    format!("请联网核实「{}」的现行有效精确条文内容及修订年份，如不存在请明确指出。", cite),
                                    ctx,
                                );
                            }
                        }
                    });
                }

                // XyzCode Structured Artifact Cards (`create_artifact` -> 1-click Document Reader!)
                if !m.artifacts.is_empty() {
                    ui.add_space(6.0);
                    for art in &m.artifacts {
                        Frame::NONE
                            .fill(p.card)
                            .corner_radius(CornerRadius::same(10))
                            .stroke(Stroke::new(1.0_f32, p.accent_border))
                            .inner_margin(Margin::symmetric(11, 8))
                            .show(ui, |ui| {
                                let total_w = ui.available_width();
                                ui.vertical(|ui| {
                                    ui.set_width(total_w);
                                    ui.horizontal(|ui| {
                                        pill_badge(ui, p, "文档产物", Tone::Brand);
                                        let title_w = (total_w - 204.0).max(80.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(title_w, 22.0),
                                            egui::Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&art.title)
                                                            .color(p.fg)
                                                            .strong()
                                                            .size(12.2),
                                                    )
                                                    .truncate(),
                                                );
                                            },
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if btn_ghost(ui, p, "定位").clicked() {
                                                let full = self.orch.workspace_dir().join(&art.path);
                                                match reveal_in_file_manager(&full) {
                                                    Ok(msg) => self.set_toast(msg),
                                                    Err(e) => self.set_toast(e),
                                                }
                                            }
                                            if btn_accent(ui, p, "打开阅读").clicked() {
                                                let full = self.orch.workspace_dir().join(&art.path);
                                                let md = std::fs::read_to_string(&full)
                                                    .unwrap_or_else(|e| format!("无法读取文档 `{}`: {}", art.path, e));
                                                self.artifact_inline_comments.clear();
                                                self.artifact_comment_target = None;
                                                self.artifact_comment_draft.clear();
                                                self.artifact_reader_modal = Some((art.title.clone(), art.path.clone(), md));
                                            }
                                        });
                                    });
                                    if !art.summary.is_empty() {
                                        ui.add_space(3.0);
                                        ui.label(
                                            RichText::new(&art.summary)
                                                .color(p.fg_muted)
                                                .size(10.8),
                                        );
                                    }
                                });
                            });
                        ui.add_space(4.0);
                    }
                }

                // Clickable File:Line Jump Chips for workspace files mentioned inside assistant reply
                let mentioned_refs = extract_file_line_refs(&m.content, &self.flat_files, 4);
                if !mentioned_refs.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                        for (mf, line_opt) in mentioned_refs {
                            let short = mf.rsplit('/').next().unwrap_or(&mf);
                            let chip_lbl = match line_opt {
                                Some(ln) => format!("↗ {}:{}", short, ln),
                                None => format!("↗ {}", short),
                            };
                            if btn_ghost(ui, p, &chip_lbl)
                                .on_hover_text(format!("点击在右侧检查器预览 {}", mf))
                                .clicked()
                            {
                                if let Ok(txt) = std::fs::read_to_string(self.orch.workspace_dir().join(&mf)) {
                                    let snippet = if let Some(target_ln) = line_opt {
                                        let start = target_ln.saturating_sub(12).max(1);
                                        txt.lines()
                                            .enumerate()
                                            .skip(start - 1)
                                            .take(60)
                                            .map(|(i, l)| {
                                                let ln = i + 1;
                                                if ln == target_ln {
                                                    format!(">>> {:>4} | {}", ln, l)
                                                } else {
                                                    format!("    {:>4} | {}", ln, l)
                                                }
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n")
                                    } else {
                                        txt.chars().take(6000).collect()
                                    };
                                    self.preview_file = Some((mf, snippet));
                                    self.inspector_open = true;
                                    self.inspector_tab = InspectorTab::FilesAndCkpt;
                                }
                            }
                        }
                    });
                }

                // XyzCode Expandable Tool Call Micro-Cards (sleek single-row frosted capsule, expands on click!)
                if !m.tool_calls.is_empty() {
                    ui.add_space(6.0);
                    for (t_idx, tc) in m.tool_calls.iter().enumerate() {
                        let tc_key = format!("{}_{}_{}", m.id, t_idx, tc.id);
                        let is_open = self.expanded_tool_calls.contains(&tc_key);
                        let saved = tc.raw_output_chars.saturating_sub(tc.compressed_chars);
                        let dot_col = match tc.status.as_str() {
                            "done" => p.success,
                            "blocked" => p.orange,
                            "error" => p.danger,
                            _ => p.warning,
                        };
                        Frame::NONE
                            .fill(if is_open { p.card_elevated } else { p.card })
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0_f32, if is_open { p.border_strong } else { p.border }))
                            .inner_margin(Margin::symmetric(9, 5))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    let hdr_resp = ui
                                        .horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let (dr, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                            ui.painter().circle_filled(dr.center(), 3.0, dot_col);
                                            let arrow = if is_open { "▾" } else { "›" };
                                            let lbl = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(format!("{} {}", arrow, tc.name))
                                                            .monospace()
                                                            .color(p.fg)
                                                            .strong()
                                                            .size(11.2),
                                                    )
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text("点击展开/收起工具入参与输出详情");
                                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                if saved > 0 {
                                                    ui.label(
                                                        RichText::new(format!("ACI -{} chars", saved))
                                                            .monospace()
                                                            .color(p.success_fg)
                                                            .size(10.0),
                                                    );
                                                    ui.label(RichText::new("·").color(p.fg_subtle).size(10.0));
                                                }
                                                ui.label(
                                                    RichText::new(format!("{}ms · {}", tc.duration_ms, tc.status))
                                                        .monospace()
                                                        .color(p.fg_subtle)
                                                        .size(10.0),
                                                );
                                            });
                                            lbl
                                        })
                                        .inner;
                                    if hdr_resp.clicked() {
                                        if is_open {
                                            self.expanded_tool_calls.remove(&tc_key);
                                        } else {
                                            self.expanded_tool_calls.insert(tc_key.clone());
                                        }
                                    }
                                    if is_open {
                                        ui.add_space(5.0);
                                        hairline_divider(ui, p);
                                        ui.add_space(4.0);
                                        if !tc.args_summary.is_empty() {
                                            ui.label(
                                                RichText::new(format!("入参: {}", tc.args_summary))
                                                    .monospace()
                                                    .color(p.fg_muted)
                                                    .size(10.4),
                                            );
                                        }
                                        if !tc.result_summary.is_empty() {
                                            ui.label(
                                                RichText::new(format!("输出: {}", tc.result_summary))
                                                    .monospace()
                                                    .color(p.fg_subtle)
                                                    .size(10.4),
                                            );
                                        }
                                    }
                                });
                            });
                        ui.add_space(3.0);
                    }
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    if chrome_icon_action(ui, p, NavIcon::Copy, "复制", None).clicked() {
                        ctx.copy_text(m.content.clone());
                        self.set_toast("已复制到剪贴板");
                    }
                    if chrome_icon_action(ui, p, NavIcon::GitBranch, "分叉 Turn+FS", None)
                        .on_hover_text("F1 原子状态分叉：同步分叉此轮对话、70/30 账本与 W@Turn 文件视图")
                        .clicked()
                    {
                        match self.orch.atomic_fork_at_turn(m.turn) {
                            Ok(res) => {
                                self.set_toast(res.summary);
                                self.refresh_workspace_views();
                            }
                            Err(e) => self.set_toast(format!("原子分叉失败: {}", e)),
                        }
                    }
                    if chrome_icon_action(ui, p, NavIcon::Brain, "存银行", None)
                        .on_hover_text("L0 抽丝剥茧提纯并存入上下文银行，供其他会话 `#` 秒调")
                        .clicked()
                    {
                        let title = format!("Turn #{} 提纯上下文", m.turn);
                        match self.orch.distill_and_save_to_bank(&title, &m.content, BankCategory::SessionPattern, false) {
                            Ok((entry, rpt)) => {
                                self.set_toast(format!(
                                    "已抽丝剥茧存入银行 #{}（压缩 {}%，省约 {} Token）",
                                    entry.shortcut, rpt.saved_pct, rpt.estimated_tokens_saved
                                ));
                            }
                            Err(e) => self.set_toast(format!("存入银行失败: {}", e)),
                        }
                    }
                    if btn_ghost(ui, p, "❝ 引用")
                        .on_hover_text("引用本条回复的核心片段到输入框，精准追问或纠偏 (Cite)")
                        .clicked()
                    {
                        let snippet: String = m
                            .content
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty() && !l.starts_with("```"))
                            .take(2)
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(120)
                            .collect();
                        self.chat_input
                            .insert_str(0, &format!("> {}\n针对上述内容：", snippet));
                        self.set_toast("已引用该条回复到输入框，可直接追问或纠偏");
                    }
                    if !is_busy && btn_ghost(ui, p, "↻ 重答")
                        .on_hover_text("精确基于本轮对应的用户指令重新生成回答")
                        .clicked()
                    {
                        if let Some(prev_q) = self.orch.prompt_for_assistant_turn(m.turn) {
                            self.chat_scroll_pinned_bottom = true;
                            self.send_chat_async(prev_q, ctx);
                        }
                    }
                    if !is_busy {
                        ui.menu_button(RichText::new("✦ 精修 ▾").color(p.fg_muted).size(10.8), |ui| {
                            if ui.button("费曼重讲（大白话拆解隐藏坑）").clicked() {
                                let _ = self.orch.set_turn_cognitive_lens(Some("feynman"));
                                if let Some(l) = focusdeck_core::cognitive_lens::find_lens_by_id("feynman") {
                                    self.chat_input = l.quick_action_prompt.to_string();
                                    self.set_toast("已开启「费曼学习法」并填入大白话检验指令");
                                }
                                ui.close_menu();
                            }
                            if ui.button("奥卡姆瘦身（排查冗余抽象）").clicked() {
                                let _ = self.orch.set_turn_cognitive_lens(Some("occams_razor"));
                                if let Some(l) = focusdeck_core::cognitive_lens::find_lens_by_id("occams_razor") {
                                    self.chat_input = l.quick_action_prompt.to_string();
                                    self.set_toast("已开启「奥卡姆剃刀」并填入精简自检指令");
                                }
                                ui.close_menu();
                            }
                            if ui.button("隔离盲审（/side 交叉验证）").clicked() {
                                self.show_side_drawer = true;
                                let snippet: String = m.content.chars().take(1200).collect();
                                let q = format!(
                                    "【交叉验证·独立盲审】请完全独立地审查以下结论与改动，不要顺着原结论附和，重点挑出隐藏缺陷、边界遗漏和冗余抽象：\n\n{}",
                                    snippet
                                );
                                self.ask_side_async(q, ctx);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("导出纯净汇报稿 (.md)").clicked() {
                                match self.orch.export_clean_executive_report(Some(&m.id), false) {
                                    Ok(path) => {
                                        ctx.copy_text(path.display().to_string());
                                        self.set_toast(format!("已导出 Markdown 汇报稿（路径已复制）：{}", path.display()));
                                    }
                                    Err(e) => self.set_toast(e),
                                }
                                ui.close_menu();
                            }
                            if ui.button("导出精美汇报稿 (.html)").clicked() {
                                match self.orch.export_clean_executive_report(Some(&m.id), true) {
                                    Ok(path) => {
                                        ctx.copy_text(path.display().to_string());
                                        self.set_toast(format!("已导出独立 HTML 汇报稿（路径已复制）：{}", path.display()));
                                    }
                                    Err(e) => self.set_toast(e),
                                }
                                ui.close_menu();
                            }
                        });
                    }
                    let hit_limit = m.turn_metrics.as_ref().map(|tm| tm.hit_step_limit).unwrap_or(false)
                        || m.content.contains("手动停止生成")
                        || m.content.contains("步数上限");
                    if !is_busy && hit_limit && btn_accent(ui, p, "▸ 继续")
                        .on_hover_text("从当前进度无缝继续执行剩余步骤")
                        .clicked()
                    {
                        self.send_chat_async("请从刚才中止/达到步数上限的位置无缝继续完成剩余任务。".into(), ctx);
                    }
                    let metrics_note = if let Some(ref tm) = m.turn_metrics {
                        let sec = tm.duration_ms as f64 / 1000.0;
                        let k_tau = tm.weighted_tau as f64 / 1000.0;
                        if tm.cached_tokens > 0 {
                            format!(" · {:.1}k τ (缓存 {}%) · {:.1}s", k_tau, tm.cache_hit_pct(), sec)
                        } else if tm.weighted_tau > 0 {
                            format!(" · {:.1}k τ · {:.1}s", k_tau, sec)
                        } else {
                            format!(" · {:.1}s", sec)
                        }
                    } else {
                        String::new()
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} · Turn #{}{}",
                            m.model_label.as_deref().unwrap_or("Pure Rust"),
                            m.turn,
                            metrics_note
                        ))
                        .color(p.fg_subtle)
                        .size(10.6),
                    );
                    if m.compacted {
                        pill_badge(ui, p, "0.6E 软压", Tone::Neutral);
                    }
                    if msgs.last().map(|last| last.id == m.id).unwrap_or(false) {
                        if let Some(trace) = self.orch.last_recall_trace() {
                            if !trace.hits.is_empty()
                                && btn_ghost(
                                    ui,
                                    p,
                                    &format!("◆ 记忆×{} · {:.1}ms", trace.hits.len(), trace.elapsed_ms),
                                )
                                .on_hover_text("展开右侧 4 路召回 X 光透视镜（支持一键置顶硬指令 / 撤销 / 跳原文）")
                                .clicked()
                            {
                                self.inspector_open = true;
                                self.inspector_tab = crate::state::InspectorTab::Memory;
                                self.save_ui_prefs();
                            }
                        }
                    }
                });
                ui.add_space(16.0);
            }
        }

        // XyzCode `Update from worker` quiet cards for recent background tasks
        for t in tasks.iter().take(2) {
            let st_col = match t.status {
                TaskStatus::Done => p.success,
                TaskStatus::Stalled | TaskStatus::Failed => p.danger,
                _ => p.warning,
            };
            chrome_worker_update_card(
                ui,
                p,
                &t.title,
                &format!("{} · {}τ", t.routed_model, t.token_ledger.weighted_tau),
                if t.last_summary.is_empty() { "后台隔离 Worktree 执行中..." } else { &t.last_summary },
                st_col,
            );
            ui.add_space(10.0);
        }

        if is_busy {
            let preview = self.orch.streaming_preview.lock().map(|s| s.clone()).unwrap_or_default();
            let live_reason = self.orch.streaming_reasoning.lock().map(|s| s.clone()).unwrap_or_default();
            let live_steps = self.orch.live_plan_steps.lock().map(|s| s.clone()).unwrap_or_default();
            let live_tools = self.orch.live_tool_calls.lock().map(|s| s.clone()).unwrap_or_default();
            let beat = self.orch.live_heartbeat.lock().map(|s| s.clone()).unwrap_or_default();
            let t_now = ui.input(|i| i.time);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));

            Frame::NONE
                .fill(p.card)
                .corner_radius(CornerRadius::same(12))
                .stroke(Stroke::new(1.0_f32, p.accent_border))
                .shadow(egui::Shadow {
                    offset: [0, 3],
                    blur: 14,
                    spread: 0,
                    color: if p.is_dark {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 72)
                    } else {
                        Color32::from_rgba_unmultiplied(13, 148, 136, 14)
                    },
                })
                .inner_margin(Margin::symmetric(14, 11))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        let card_w = ui.available_width();
                        ui.set_width(card_w);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            paint_chrome_spinner(ui.painter(), r.center(), 6.2, p.accent, t_now);
                            ui.label(
                                RichText::new(if beat.is_empty() { "正在深度思考与规划…" } else { &beat })
                                    .color(p.fg)
                                    .strong()
                                    .size(12.2),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                pill_badge(ui, p, "Esc 停止", Tone::Neutral);
                            });
                        });

                        if !live_steps.is_empty() {
                            ui.add_space(7.0);
                            render_plan_steps_card(ui, p, &live_steps, true);
                        }
                        if !live_reason.is_empty() {
                            ui.add_space(6.0);
                            Frame::NONE
                                .fill(p.card_elevated)
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .inner_margin(Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new("深度思考链").color(p.accent_fg).strong().size(10.6));
                                    let tail: String = live_reason.chars().rev().take(360).collect::<String>().chars().rev().collect();
                                    ui.label(RichText::new(tail).color(p.fg_subtle).size(10.8));
                                });
                        }
                        if !live_tools.is_empty() {
                            ui.add_space(7.0);
                            for lt in live_tools.iter().rev().take(5).rev() {
                                Frame::NONE
                                    .fill(p.tab_strip)
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if lt.status == "running" {
                                                let (r, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                                                paint_chrome_spinner(ui.painter(), r.center(), 4.2, p.warning, t_now);
                                                ui.label(RichText::new(format!("{} · 执行中…", lt.name)).monospace().color(p.fg).size(11.0));
                                            } else {
                                                let c = if lt.status == "done" { p.success } else { p.danger };
                                                let mark = if lt.status == "done" { "✓" } else { "×" };
                                                ui.label(RichText::new(mark).color(c).strong().size(11.0));
                                                ui.label(
                                                    RichText::new(format!("{} · {}ms", lt.name, lt.duration_ms))
                                                        .monospace()
                                                        .color(p.fg_muted)
                                                        .size(10.8),
                                                );
                                            }
                                        });
                                    });
                                ui.add_space(3.0);
                            }
                        }

                        if preview.is_empty() {
                            ui.add_space(8.0);
                            paint_shimmer_bar(ui, p, card_w * 0.92, 9.0, 0.0, t_now);
                            ui.add_space(5.0);
                            paint_shimmer_bar(ui, p, card_w * 0.76, 9.0, 0.18, t_now);
                            ui.add_space(5.0);
                            paint_shimmer_bar(ui, p, card_w * 0.54, 9.0, 0.36, t_now);
                        }
                    });
                });

            if !preview.is_empty() {
                ui.add_space(8.0);
                rich_markdown_block(ui, p, &preview);
            }
        }
    }
}

/// Renders an XyzCode Live/Persisted Plan Execution Checklist Card cleanly inside the chat stream.
fn render_plan_steps_card(ui: &mut egui::Ui, p: &Palette, steps: &[PlanStep], is_live: bool) {
    let done_cnt = steps.iter().filter(|s| s.status == "done").count();
    let ratio = if steps.is_empty() {
        0.0_f32
    } else {
        (done_cnt as f32 / steps.len() as f32).clamp(0.0, 1.0)
    };
    Frame::NONE
        .fill(p.card)
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0_f32, if is_live { p.accent } else { p.border }))
        .inner_margin(Margin::symmetric(11, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                pill_badge(ui, p, if is_live { "执行清单 · 进行中" } else { "执行清单" }, if is_live { Tone::Brand } else { Tone::Neutral });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} / {} 完成", done_cnt, steps.len()))
                            .color(if done_cnt == steps.len() { p.success_fg } else { p.fg_muted })
                            .strong()
                            .size(10.8),
                    );
                });
            });
            ui.add_space(5.0);
            let bar_w = ui.available_width().max(40.0);
            let (bar_r, _) = ui.allocate_exact_size(Vec2::new(bar_w, 3.5), Sense::hover());
            ui.painter().rect_filled(bar_r, CornerRadius::same(2), p.tab_strip);
            if ratio > 0.0 {
                let fill_r = egui::Rect::from_min_size(bar_r.min, Vec2::new((bar_w * ratio).max(6.0), 3.5));
                ui.painter().rect_filled(
                    fill_r,
                    CornerRadius::same(2),
                    if done_cnt == steps.len() { p.success } else { p.accent },
                );
            }
            ui.add_space(6.0);
            for st in steps {
                let (mark, col) = match st.status.as_str() {
                    "done" => ("✓", p.success_fg),
                    "in_progress" => ("●", p.accent_fg),
                    "failed" => ("×", p.danger_fg),
                    _ => ("○", p.fg_subtle),
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(mark).color(col).strong().size(11.6));
                    let txt = if st.status == "in_progress" {
                        RichText::new(&st.title).color(p.fg).strong().size(11.6)
                    } else if st.status == "done" {
                        RichText::new(&st.title).color(p.fg_muted).size(11.4)
                    } else {
                        RichText::new(&st.title).color(p.fg_subtle).size(11.4)
                    };
                    ui.label(txt);
                });
            }
        });
}
