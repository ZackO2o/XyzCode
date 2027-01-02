//! Floating Elevated Pill Composer, `@`/`/`/`#` Autocomplete Strips, Speculative Queue,
//! `/side` Drawer, Cognitive Lens & Pro Vocabulary Popovers, and Bottom Telemetry Strip.

use crate::i18n::tr;
use crate::state::{FocusDeckApp, MainTab};
use crate::theme::Palette;
use crate::widgets::{
    btn_accent, btn_ghost, btn_secondary, btn_stable_busy, chrome_icon_action,
    chrome_send_circle_btn, hairline_divider, pill_badge, studio_text_input, truncate_chars,
    NavIcon, Tone,
};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};
use focusdeck_core::oracle::{MoveCondition, MoveStatus};
use focusdeck_core::tools::{
    desktop::{paste_clipboard_image_attachment, run_desktop_screenshot},
    load_image_attachment,
};
use focusdeck_core::types::{
    ComputeProfile, ComputeSpec, InteractionMode, PermissionLevel, ReasoningEffort,
};

/// Shared quiet pill button used across the composer bottom bar (eliminates repeated styling boilerplate).
fn composer_quiet_pill(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    active: bool,
    size: f32,
) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .color(if active { p.accent_fg } else { p.fg_muted })
                .size(size),
        )
        .fill(if active { p.accent_surface } else { Color32::TRANSPARENT })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn composer_popover_frame(p: &Palette, margin: Margin) -> Frame {
    Frame::NONE
        .fill(p.card)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: if p.is_dark { 18 } else { 14 },
            spread: 0,
            color: if p.is_dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 120)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 18)
            },
        })
        .inner_margin(margin)
}

impl FocusDeckApp {
    pub(super) fn render_chat_composer_area(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
        is_busy: bool,
        is_fresh_welcome: bool,
    ) {
        self.render_composer_autocomplete_and_strips(ui, ctx, p);
        self.render_side_chat_drawer(ui, ctx, p);

        // Pre-evaluate L0 Cognitive Lens suggestion so at most 1 calm strip sits above the composer.
        let any_popover_open = self.show_composer_vocab
            || self.show_composer_lenses
            || self.show_pii_popover
            || self.show_composer_attach;
        let changed_files_n = self.diff_cache.2.len();
        let changed_lines_n: usize = self.diff_cache.2.iter().map(|d| d.additions + d.deletions).sum();
        let lens_guidance = self
            .orch
            .suggest_cognitive_lenses(&self.chat_input, changed_files_n, changed_lines_n);
        let lens_st_now = self.orch.active_cognitive_lenses();
        let unapplied_sugs: Vec<_> = lens_guidance
            .suggestions
            .iter()
            .filter(|s| {
                lens_st_now.turn_lens.as_deref() != Some(s.lens_id.as_str())
                    && lens_st_now.base_lens.as_deref() != Some(s.lens_id.as_str())
            })
            .collect();
        let hint_key = format!(
            "{}:{}:{}",
            lens_guidance.category_hint,
            unapplied_sugs.first().map(|s| s.lens_id.as_str()).unwrap_or(""),
            lens_guidance.compound_candidate.is_some()
        );
        let has_draft_text = !self.chat_input.trim().is_empty();
        let show_lens_strip = !any_popover_open
            && (!unapplied_sugs.is_empty() || lens_guidance.compound_candidate.is_some())
            && self.lens_hint_dismissed_key != hint_key
            && (has_draft_text || !is_fresh_welcome);

        if !any_popover_open && !show_lens_strip && (!is_fresh_welcome || has_draft_text) {
            self.render_live_mind_read_bar(ui, p, is_busy);
        }

        // Upward floating composer popovers (mutually exclusive & always reachable regardless of welcome state)
        self.render_composer_attach_strip(ui, p);
        self.render_pii_shield_popover(ui, p);
        self.render_vernacular_upgrade_strip(ui, p);
        self.render_domain_vocab_popover(ui, p);
        self.render_composer_lens_popover(ui, ctx, p);

        if show_lens_strip {
            self.render_lens_whisper_strip(ui, p, &lens_guidance, &unapplied_sugs, &hint_key);
        }

        // T3 Paste Secret Guard: detect plaintext API keys / `KEY=value` before sending to cloud LLM!
        let cur_len = self.chat_input.len();
        if cur_len >= 14 && cur_len != self.paste_secret_dismissed_len {
            let secrets = focusdeck_core::t3_powerpack::detect_pasted_secrets(&self.chat_input);
            if !secrets.is_empty() {
                Frame::NONE
                    .fill(p.warning_surface)
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0_f32, p.warning.gamma_multiply(0.5)))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            pill_badge(ui, p, &format!("🔒 检测到 {} 处明文密钥", secrets.len()), Tone::Warning);
                            let sample = secrets
                                .iter()
                                .take(2)
                                .map(|s| format!("{} ({})", s.suggested_name, s.masked_preview))
                                .collect::<Vec<_>>()
                                .join(" · ");
                            ui.label(RichText::new(sample).color(p.warning_fg).size(10.8));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, p, "忽略").clicked() {
                                    self.paste_secret_dismissed_len = cur_len;
                                }
                                if btn_secondary(ui, p, "🔒 锁进保险箱并替换引用").clicked() {
                                    match self.orch.vault_and_redact_draft(&self.chat_input) {
                                        Ok((redacted, n, saved)) => {
                                            self.chat_input = redacted;
                                            self.paste_secret_dismissed_len = self.chat_input.len();
                                            self.set_toast(if saved {
                                                format!("已将 {} 条明文密钥加密锁入 secrets.vault 并替换为安全引用！", n)
                                            } else {
                                                format!("已将 {} 条明文密钥替换为安全占位引用（解锁保险箱后可自动存密）", n)
                                            });
                                        }
                                        Err(e) => self.set_toast(e),
                                    }
                                }
                            });
                        });
                    });
                ui.add_space(5.0);
            }
        }

        // T3 32 KiB Large-Paste Auto-Chip Folding: keeps composer silky-smooth on giant stack traces / JSON!
        if self.chat_input.len() >= focusdeck_core::t3_powerpack::LARGE_PASTE_THRESHOLD_BYTES {
            let huge = std::mem::take(&mut self.chat_input);
            match focusdeck_core::t3_powerpack::fold_large_paste_to_chip(&self.orch.state_dir, &huge) {
                Ok(att) => {
                    self.set_toast(format!("已自动将超长粘贴折叠为附件芯片：{}", att.label));
                    self.pending_large_pastes.push(att);
                }
                Err(_) => {
                    self.chat_input = huge;
                }
            }
        }
        if !self.pending_large_pastes.is_empty() {
            let mut drop_idx: Option<usize> = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                for (idx, lp) in self.pending_large_pastes.iter().enumerate() {
                    Frame::NONE
                        .fill(p.card_elevated)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(RichText::new(format!("📄 {}", lp.label)).color(p.fg).size(10.8))
                                    .on_hover_text(format!("{}\n{}", lp.preview, lp.saved_path.display()));
                                if btn_ghost(ui, p, "×").clicked() {
                                    drop_idx = Some(idx);
                                }
                            });
                        });
                }
            });
            if let Some(i) = drop_idx {
                self.pending_large_pastes.remove(i);
            }
            ui.add_space(4.0);
        }

        self.render_composer_input_box(ui, ctx, p, is_busy);
        self.render_composer_telemetry_strip(ui, p);
    }

    fn render_composer_autocomplete_and_strips(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
    ) {
        // 1. `@` File Mention Autocomplete or `/` Slash Command Strip
        let trailing_at = self
            .chat_input
            .split_whitespace()
            .last()
            .and_then(|t| t.strip_prefix('@'))
            .filter(|_| !self.chat_input.ends_with(' '));
        if let Some(prefix) = trailing_at {
            let q = prefix.to_lowercase();
            let matches: Vec<String> = self
                .flat_files
                .iter()
                .filter(|f| q.is_empty() || f.to_lowercase().contains(&q))
                .take(5)
                .cloned()
                .collect();
            if !matches.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    ui.label(RichText::new("@FS-Direct:").color(p.fg_subtle).size(10.8));
                    for mfile in matches {
                        let short = mfile.rsplit('/').next().unwrap_or(&mfile);
                        if btn_secondary(ui, p, short).on_hover_text(&mfile).clicked() {
                            if let Some(pos) = self.chat_input.rfind('@') {
                                self.chat_input.truncate(pos);
                            }
                            self.chat_input.push_str(&format!("@{} ", mfile));
                        }
                    }
                });
                ui.add_space(4.0);
            }
        } else if self.chat_input.trim_start().starts_with('/') {
            let q = self.chat_input.trim().to_lowercase();
            const SLASH_CMDS: &[(&str, &str)] = &[
                ("/side", "零污染旁问"),
                ("/vocab", "职业行家积木与参考辞典"),
                ("/lens", "9大思维法与复利"),
                ("/intent", "切换职业读心启动台"),
                ("/plugins", "全生态插件市场"),
                ("/pet", "数码蛋宠物殿堂"),
                ("/metaverse", "数码蛋元宇宙广场"),
                ("/wellness", "记录一次起身活动休息"),
                ("/第一性", "复现找根因"),
                ("/费曼", "大白话讲透"),
                ("/奥卡姆", "极简去冗余"),
                ("/金字塔", "结论先行结构化"),
                ("/二八", "抓关键20%杠杆"),
                ("/mvp", "最小闭环先跑通"),
                ("/盲审", "独立交叉验证"),
                ("/消融", "删冗余转硬护栏"),
                ("/复利", "沉淀跨模型原则"),
                ("/brain", "活体认识论大脑"),
                ("/review", "混合审阅台"),
                ("/impact", "行为影响简报"),
                ("/archeology", "Git 隐性决策考古"),
                ("/reflect", "认识论综合反思"),
                ("/new-part", "开启新分节"),
                ("/role", "切换角色权限锁"),
                ("/rules", "项目规则体检"),
                ("/repomap", "仓库骨架索引"),
                ("/pr", "一键生成 PR"),
                ("/arena", "双模型赛马"),
                ("/fork", "原子分叉 Turn+FS"),
                ("/gc", "扁平快照 GC"),
                ("/compact", "0.6E 软压"),
                ("/digest", "零 Token 日报"),
                ("/evolve", "L5 自进化"),
                ("/mode", "切换 K≥3/K=1"),
                ("/steps", "调整步数上限"),
                ("/theme", "切换明暗主题"),
                ("/gateway", "安全与 MCP 网关"),
                ("/term", "切到块状终端"),
            ];
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                for (sc, desc) in SLASH_CMDS {
                    if sc.starts_with(&q) || q == "/" {
                        if btn_secondary(ui, p, &format!("{} {}", sc, desc)).clicked() {
                            if matches!(*sc, "/role" | "/reflect" | "/side" | "/fork" | "/new-part") {
                                self.chat_input = format!("{} ", sc);
                            } else {
                                self.chat_input.clear();
                                let _ = self.try_run_slash_command(sc, ctx);
                            }
                        }
                    }
                }
            });
            ui.add_space(4.0);
        }

        // 2. Context Bank `#shortcut` autocomplete
        let hash_query = self.chat_input.rsplit_once('#').and_then(|(prefix, tail)| {
            if !tail.contains(' ')
                && !tail.contains('\n')
                && (prefix.is_empty() || prefix.ends_with(char::is_whitespace))
            {
                Some(tail.to_string())
            } else {
                None
            }
        });
        if let Some(hq) = hash_query {
            let bank_lim = if self
                .orch
                .has_companion_skill(focusdeck_core::pet_ecosystem::PetSkill::MemorySniffer)
            {
                8
            } else {
                5
            };
            let bank_hits = self.orch.search_bank_entries(&hq, bank_lim);
            if !bank_hits.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    ui.label(RichText::new("#上下文银行:").color(p.accent_fg).strong().size(10.8));
                    for entry in bank_hits {
                        let label = format!("#{} {}", entry.shortcut, truncate_chars(&entry.title, 10));
                        if btn_secondary(ui, p, &label).on_hover_text(&entry.content).clicked() {
                            if let Some(pos) = self.chat_input.rfind('#') {
                                self.chat_input.truncate(pos);
                            }
                            if let Some(w) = self.orch.withdraw_bank_entry(&entry.id) {
                                self.chat_input.push_str(&w.content);
                                self.chat_input.push(' ');
                                self.set_toast(format!("已从上下文银行支取 #{}", w.shortcut));
                            }
                        }
                    }
                });
                ui.add_space(4.0);
            }
        }

        // 3. Speculative Next-Move Queue Strip
        let coord_moves: Vec<_> = self
            .orch
            .list_speculative_moves(Some("coordinator"))
            .into_iter()
            .filter(|m| matches!(m.status, MoveStatus::Pending | MoveStatus::Frozen))
            .take(2)
            .collect();
        if !coord_moves.is_empty() {
            Frame::NONE
                .fill(p.card_elevated)
                .corner_radius(CornerRadius::same(8))
                .stroke(Stroke::new(1.0_f32, p.border))
                .inner_margin(Margin::symmetric(9, 5))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        for mv in &coord_moves {
                            ui.horizontal(|ui| {
                                pill_badge(ui, p, &format!("预排 +{}", mv.step_order), Tone::Brand);
                                pill_badge(
                                    ui,
                                    p,
                                    if mv.status == MoveStatus::Frozen {
                                        "冻结"
                                    } else {
                                        mv.condition.short_tag()
                                    },
                                    if mv.status == MoveStatus::Frozen {
                                        Tone::Danger
                                    } else {
                                        Tone::Success
                                    },
                                );
                                ui.label(RichText::new(truncate_chars(&mv.prompt, 30)).color(p.fg).size(11.0));
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if btn_ghost(ui, p, "×").on_hover_text("撤回预排招式").clicked() {
                                        let _ = self.orch.cancel_speculative_move(&mv.id);
                                    }
                                    if mv.status == MoveStatus::Frozen && btn_ghost(ui, p, "解冻").clicked() {
                                        let _ = self.orch.unfreeze_speculative_move(&mv.id);
                                    }
                                });
                            });
                        }
                    });
                });
            ui.add_space(4.0);
        }

        // 4. Causal Oracle 4.0 historical dead-end / procedural skill warning pill
        if self.chat_input.trim().chars().count() >= 6 && !self.chat_input.trim_start().starts_with('/') {
            let advice = self.orch.epistemic_causal_oracle_for_draft(&self.chat_input);
            if let Some(ref warn) = advice.warning_summary {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    pill_badge(
                        ui,
                        p,
                        if advice.matched_dead_ends > 0 { "⚠ 因果预言机 4.0" } else { "⚡ 肌肉操作记忆" },
                        if advice.matched_dead_ends > 0 { Tone::Orange } else { Tone::Success },
                    );
                    ui.label(RichText::new(truncate_chars(warn, 64)).color(p.fg_muted).size(11.0));
                    if let Some((lbl, move_prompt)) = advice.defensive_move {
                        if btn_secondary(ui, p, &format!("+ {}", lbl)).clicked() {
                            self.chat_input.push_str(&format!("\n{}", move_prompt));
                        }
                    }
                });
                ui.add_space(4.0);
            }
        }

        // 5. Pending Vision Image Attachments strip
        if !self.pending_images.is_empty() {
            let mut remove_idx = None;
            ui.horizontal_wrapped(|ui| {
                for (idx, img) in self.pending_images.iter().enumerate() {
                    pill_badge(
                        ui,
                        p,
                        &format!("[图] {} ({}x{})", truncate_chars(&img.label, 14), img.width, img.height),
                        Tone::Purple,
                    );
                    if btn_ghost(ui, p, "×").clicked() {
                        remove_idx = Some(idx);
                    }
                }
            });
            if let Some(i) = remove_idx {
                self.pending_images.remove(i);
            }
            ui.add_space(4.0);
        }
    }

    fn render_side_chat_drawer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        if !self.show_side_drawer {
            return;
        }
        Frame::NONE
            .fill(p.card_elevated)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.1_f32, p.accent))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        pill_badge(ui, p, "/side 临时旁白", Tone::Brand);
                        ui.add(
                            egui::Label::new(
                                RichText::new("只读快照 · 问完即走 · 不写入主会话")
                                    .color(p.fg_subtle)
                                    .size(10.6),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "×").clicked() {
                                self.show_side_drawer = false;
                            }
                            if btn_ghost(ui, p, "清空").clicked() {
                                if let Ok(mut list) = self.side_qa.lock() {
                                    list.clear();
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let qa_snap = self.side_qa.lock().map(|g| g.clone()).unwrap_or_default();
                    egui::ScrollArea::vertical()
                        .id_salt("xyz_side_qa_scroll")
                        .max_height(106.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if qa_snap.is_empty() {
                                ui.label(
                                    RichText::new("示例：主线跑长任务时，在这里速查某个函数或语法，零污染主上下文。")
                                        .color(p.fg_subtle)
                                        .size(11.0),
                                );
                            }
                            for (q, a) in &qa_snap {
                                ui.label(RichText::new(format!("Q: {}", q)).color(p.fg).strong().size(11.2));
                                ui.label(RichText::new(a).color(p.fg_muted).size(11.0));
                                ui.add_space(3.0);
                            }
                        });
                    ui.add_space(4.0);
                    let side_busy = self.side_busy.load(std::sync::atomic::Ordering::SeqCst);
                    ui.horizontal(|ui| {
                        let se = studio_text_input(
                            ui,
                            p,
                            &mut self.side_input,
                            "临时旁问 (/side)...",
                            false,
                            (ui.available_width() - 86.0).max(120.0),
                        );
                        let fire = (se.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)))
                            || btn_stable_busy(ui, p, "旁问", "思考中…", side_busy, 74.0).clicked();
                        if fire && !side_busy && !self.side_input.trim().is_empty() {
                            let q = std::mem::take(&mut self.side_input);
                            self.ask_side_async(q, ctx);
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }

    fn render_composer_attach_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.show_composer_attach {
            return;
        }
        Frame::NONE
            .fill(p.card)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0_f32, p.border))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    if btn_ghost(ui, p, "本地图片").clicked() {
                        self.show_composer_attach = false;
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
                            .pick_file()
                        {
                            match load_image_attachment(&file, None) {
                                Ok(att) => {
                                    self.set_toast(format!(
                                        "已附加视觉图像：{} ({}x{})",
                                        att.label, att.width, att.height
                                    ));
                                    self.pending_images.push(att);
                                }
                                Err(e) => self.set_toast(e),
                            }
                        }
                    }
                    if btn_ghost(ui, p, "📸 截窗+上下文 (Ctrl+Shift+S)").clicked() {
                        self.show_composer_attach = false;
                        match focusdeck_core::t3_powerpack::capture_active_window_snapshot(&self.orch.workspace_dir()) {
                            Ok(cap) => {
                                self.pending_images.push(cap.image);
                                self.chat_input.insert_str(
                                    0,
                                    &format!("[SnapShot · {} — {}]\n", cap.app_name, cap.window_title),
                                );
                                self.set_toast(format!("已截取前台窗口：{} ({})", cap.app_name, cap.window_title));
                            }
                            Err(e) => self.set_toast(format!("截窗失败: {}", e)),
                        }
                    }
                    if btn_ghost(ui, p, "粘贴剪贴板截图").clicked() {
                        self.show_composer_attach = false;
                        match paste_clipboard_image_attachment(&self.orch.workspace_dir()) {
                            Ok(att) => {
                                self.set_toast(format!("已从剪贴板贴图：{}x{}", att.width, att.height));
                                self.pending_images.push(att);
                            }
                            Err(e) => self.set_toast(e),
                        }
                    }
                    if btn_ghost(ui, p, "截取当前屏幕").clicked() {
                        self.show_composer_attach = false;
                        let out = run_desktop_screenshot(&self.orch.workspace_dir(), &serde_json::json!({}));
                        if out.ok {
                            for att in out.attached_images {
                                self.set_toast(format!("已截屏并附加：{}x{}", att.width, att.height));
                                self.pending_images.push(att);
                            }
                        } else {
                            self.set_toast(out.output_for_model);
                        }
                    }
                    if btn_ghost(ui, p, "+ 派发隔离任务 (Ctrl+K)").clicked() {
                        self.show_composer_attach = false;
                        self.show_dispatch_modal = true;
                    }
                });
            });
        ui.add_space(4.0);
    }

    fn render_composer_lens_popover(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
    ) {
        if !self.show_composer_lenses {
            return;
        }
        let lens_st = self.orch.active_cognitive_lenses();
        let custom_lenses = self.orch.list_custom_lenses();
        let scenarios = focusdeck_core::cognitive_lens::lens_scenario_presets();
        let active_sc_recs: &[&str] = self
            .lens_popover_scenario
            .as_deref()
            .and_then(|sid| scenarios.iter().find(|s| s.id == sid))
            .map(|s| s.recommended_ids)
            .unwrap_or(&[]);

        composer_popover_frame(p, Margin::symmetric(11, 7)).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());

                // Row 1A: Header Controls (Auto-Suggest + Ablation + Close — dedicated top row so zero collision!)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("✦ 9 大思维法与复利").color(p.fg).strong().size(11.6));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if btn_ghost(ui, p, "×").on_hover_text("收起思维面板 (Esc)").clicked() {
                            self.show_composer_lenses = false;
                        }
                        if btn_ghost(ui, p, "⚡ 消融")
                            .on_hover_text("一键运行 0-Token 规则消融体检，检查冗余旧规与漏防红线")
                            .clicked()
                        {
                            let rep = self.orch.run_rule_ablation_audit();
                            self.lens_popover_ablation_line = Some(format!(
                                "消融体检：共审计 {} 条 · 保留 {} · 建议删减 {} · 建议转硬Hook {}（可省 ~{} tok）",
                                rep.total_audited,
                                rep.keep_count,
                                rep.prune_count,
                                rep.hook_upgrade_count,
                                rep.estimated_tokens_reclaimable
                            ));
                        }
                        let mut auto_on = lens_st.auto_suggest;
                        if ui
                            .checkbox(&mut auto_on, RichText::new("智能推荐").size(10.8))
                            .on_hover_text("打字命中报错/学习/批量场景时自动轻提示可用原理")
                            .changed()
                        {
                            let _ = self.orch.set_lens_auto_suggest(auto_on);
                        }
                    });
                });
                ui.add_space(4.0);
                // Row 1B: Plain-Language Scenario Quick-Filter Chips (unobstructed full width)
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    ui.label(RichText::new("想做什么？").color(p.fg_muted).size(11.0));
                    for sc in scenarios {
                        let sel = self.lens_popover_scenario.as_deref() == Some(sc.id);
                        let r = if sel { btn_accent(ui, p, sc.label) } else { btn_ghost(ui, p, sc.label) };
                        if r.clicked() {
                            self.lens_popover_scenario = if sel { None } else { Some(sc.id.to_string()) };
                        }
                    }
                });

                ui.add_space(4.0);
                hairline_divider(ui, p);
                ui.add_space(4.0);

                // Row 2: 3-Column Plain-Language Grid (shows all 9 cards at 880px, smoothly scrolls at 680px!)
                let mut hovered_this_frame: Option<String> = None;
                let lens_grid_max_h = (ui.ctx().screen_rect().height() - 560.0).clamp(140.0, 260.0);
                egui::ScrollArea::vertical()
                    .id_salt("xyz_lens_popover_grid_scroll")
                    .max_height(lens_grid_max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.columns(3, |cols| {
                    for (cidx, stage) in focusdeck_core::cognitive_lens::LensStage::all().iter().enumerate() {
                        let col = &mut cols[cidx];
                        col.label(RichText::new(stage.short_title()).color(p.fg_subtle).strong().size(10.8));
                        col.add_space(4.0);
                        for l in focusdeck_core::cognitive_lens::lenses_by_stage(*stage) {
                            let is_turn = lens_st.turn_lens.as_deref() == Some(l.id);
                            let is_base = lens_st.base_lens.as_deref() == Some(l.id);
                            let is_rec = active_sc_recs.contains(&l.id);
                            let card_fill = if is_turn || is_base {
                                p.card_selected
                            } else if is_rec {
                                p.accent_surface
                            } else {
                                p.card_elevated
                            };
                            let card_stroke = if is_turn || is_base || is_rec {
                                Stroke::new(1.1_f32, p.accent)
                            } else {
                                Stroke::new(1.0_f32, p.border)
                            };
                            let mut pin_clicked = false;
                            let frame_out = Frame::NONE
                                .fill(card_fill)
                                .corner_radius(CornerRadius::same(7))
                                .stroke(card_stroke)
                                .inner_margin(Margin::symmetric(7, 4))
                                .show(col, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let dot_txt = if is_turn || is_base { "● " } else { "" };
                                            ui.label(
                                                RichText::new(format!("{}{}", dot_txt, l.name))
                                                    .color(if is_turn || is_base { p.accent_fg } else { p.fg })
                                                    .strong()
                                                    .size(11.6),
                                            );
                                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                let pin_lbl = if is_base { "常驻✓" } else { "常驻" };
                                                if composer_quiet_pill(ui, p, pin_lbl, is_base, 9.6)
                                                    .on_hover_text("设为跨轮常驻底色（每轮自动生效）")
                                                    .clicked()
                                                {
                                                    pin_clicked = true;
                                                }
                                            });
                                        });
                                        ui.label(RichText::new(l.plain_tagline).color(p.fg_muted).size(10.3));
                                    });
                                });
                            let resp = frame_out
                                .response
                                .interact(egui::Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.hovered() {
                                hovered_this_frame = Some(l.id.to_string());
                            }
                            if pin_clicked {
                                let next = if is_base { None } else { Some(l.id) };
                                let _ = self.orch.set_base_cognitive_lens(next);
                                self.set_toast(if next.is_some() {
                                    format!("已设「{}」为常驻思维底色", l.name)
                                } else {
                                    format!("已取消「{}」常驻底色", l.name)
                                });
                            } else if resp.clicked() {
                                let next = if is_turn { None } else { Some(l.id) };
                                let _ = self.orch.set_turn_cognitive_lens(next);
                                self.show_composer_lenses = false;
                                self.set_toast(if next.is_some() {
                                    format!("已选本轮思维：{} — {}", l.name, l.plain_tagline)
                                } else {
                                    "已取消本轮思维透镜".into()
                                });
                            }
                            col.add_space(3.0);
                        }
                    }
                });
                });
                if hovered_this_frame.is_some() {
                    self.lens_popover_hover_id = hovered_this_frame;
                }

                // Row 3: Dynamic Plain-Language Example Strip
                let preview_id = self
                    .lens_popover_hover_id
                    .as_deref()
                    .or(lens_st.turn_lens.as_deref())
                    .or(lens_st.base_lens.as_deref())
                    .or_else(|| active_sc_recs.first().copied());
                let example_text = preview_id
                    .and_then(focusdeck_core::cognitive_lens::find_lens_by_id)
                    .map(|l| format!("举个例子（{}）：{}", l.name, l.example_zh))
                    .unwrap_or_else(|| {
                        "提示：鼠标移到任意原理上看真实举例；单击立即用于本轮，点「常驻」设为每轮默认底色。".into()
                    });
                ui.add_space(3.0);
                Frame::NONE
                    .fill(p.tab_strip)
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(9, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("✦").color(p.accent_fg).strong().size(10.8));
                            ui.label(RichText::new(example_text).color(p.fg_muted).size(10.7));
                        });
                    });

                if let Some(ref ab_line) = self.lens_popover_ablation_line.clone() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        pill_badge(ui, p, "消融体检", Tone::Warning);
                        ui.label(RichText::new(ab_line).color(p.fg_muted).size(10.6));
                        if btn_ghost(ui, p, "去处理 →").clicked() {
                            self.show_composer_lenses = false;
                            self.tab = MainTab::Bank;
                            self.bank_show_lenses = true;
                            self.bank_show_epistemic = false;
                            crate::widgets::set_collapsible_sections_open(ctx, &["xyz_lens_ablation_lab"], true);
                        }
                    });
                }

                ui.add_space(5.0);

                // Row 4: Golden Combos + Custom Lenses + Inline Quick Compound Add
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    ui.label(RichText::new("黄金搭档:").color(p.fg_subtle).size(10.6));
                    for cb in focusdeck_core::cognitive_lens::lens_combo_presets() {
                        if btn_secondary(ui, p, cb.label).on_hover_text(cb.desc).clicked() {
                            let _ = self.orch.set_base_cognitive_lens(Some(cb.base_id));
                            let _ = self.orch.set_turn_cognitive_lens(Some(cb.turn_id));
                            self.show_composer_lenses = false;
                            self.set_toast(format!("已套用{}：{}", cb.label, cb.desc));
                        }
                    }
                    for cl in &custom_lenses {
                        let sel = lens_st.turn_lens.as_deref() == Some(cl.id.as_str());
                        let r = if sel { btn_accent(ui, p, &cl.name) } else { btn_ghost(ui, p, &cl.name) };
                        if r.on_hover_text(&cl.motto).clicked() {
                            let next = if sel { None } else { Some(cl.id.as_str()) };
                            let _ = self.orch.set_turn_cognitive_lens(next);
                            self.show_composer_lenses = false;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if btn_ghost(ui, p, "全部图鉴 →").clicked() {
                            self.show_composer_lenses = false;
                            self.tab = MainTab::Bank;
                            self.bank_show_lenses = true;
                            self.bank_show_epistemic = false;
                        }
                        if (if self.lens_popover_quick_compound {
                            btn_accent(ui, p, "+ 记复利")
                        } else {
                            btn_ghost(ui, p, "+ 记复利")
                        })
                        .on_hover_text("在对话框里直接记一条跨模型永久生效的复利原则")
                        .clicked()
                        {
                            self.lens_popover_quick_compound = !self.lens_popover_quick_compound;
                        }
                        if (lens_st.turn_lens.is_some() || lens_st.base_lens.is_some())
                            && btn_ghost(ui, p, "清空已选").clicked()
                        {
                            let _ = self.orch.set_turn_cognitive_lens(None);
                            let _ = self.orch.set_base_cognitive_lens(None);
                            self.set_toast("已清空常驻与本轮思维透镜");
                        }
                    });
                });

                if self.lens_popover_quick_compound {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        let te = studio_text_input(
                            ui,
                            p,
                            &mut self.lens_popover_quick_input,
                            "输入 40 字内个人复利原则（如：修 Bug 必须先给最小复现再改代码）...",
                            false,
                            (ui.available_width() - 88.0).max(120.0),
                        );
                        let enter = te.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                        if (enter || btn_accent(ui, p, "存入复利").clicked())
                            && !self.lens_popover_quick_input.trim().is_empty()
                        {
                            let txt = std::mem::take(&mut self.lens_popover_quick_input);
                            let title: String = txt.chars().take(10).collect();
                            let _ = self.orch.add_compound_rule(title, "compound", txt);
                            let _ = self.orch.sync_compound_handbook_to_workspace();
                            self.lens_popover_quick_compound = false;
                            self.set_toast("已写入个人复利手册并同步 .xyzcode/rules/compound-handbook.md（+4 XP）");
                        }
                    });
                }
            });
        });
        ui.add_space(4.0);
    }

    fn render_lens_whisper_strip(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        lens_guidance: &focusdeck_core::cognitive_lens::LensGuidance,
        unapplied_sugs: &[&focusdeck_core::cognitive_lens::LensSuggestion],
        hint_key: &str,
    ) {
        Frame::NONE
            .fill(p.card)
            .corner_radius(CornerRadius::same(9))
            .stroke(Stroke::new(1.0_f32, p.border))
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
                    if !unapplied_sugs.is_empty() {
                        ui.label(
                            RichText::new(format!("✦ {}:", lens_guidance.category_hint))
                                .color(p.accent_fg)
                                .strong()
                                .size(10.8),
                        );
                        for sug in unapplied_sugs {
                            if btn_secondary(ui, p, &format!("+ {}", sug.lens_name))
                                .on_hover_text(&sug.reason)
                                .clicked()
                            {
                                let _ = self.orch.set_turn_cognitive_lens(Some(&sug.lens_id));
                                self.set_toast(format!("已启用思维透镜：{}（{}）", sug.lens_name, sug.reason));
                            }
                        }
                    }
                    if let Some(ref cmp) = lens_guidance.compound_candidate {
                        if btn_accent(ui, p, &format!("复利沉淀 ({}次纠偏)", cmp.trigger_count))
                            .on_hover_text(&cmp.suggested_rule)
                            .clicked()
                        {
                            let _ = self.orch.add_compound_rule(
                                &cmp.suggested_title,
                                "compound",
                                &cmp.suggested_rule,
                            );
                            self.lens_hint_dismissed_key = hint_key.to_string();
                            self.set_toast("已一键沉淀至个人复利手册（跨模型生效）");
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if btn_ghost(ui, p, "×").on_hover_text("暂不提示此类建议").clicked() {
                            self.lens_hint_dismissed_key = hint_key.to_string();
                        }
                    });
                });
            });
        ui.add_space(4.0);
    }

    fn render_composer_input_box(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
        is_busy: bool,
    ) {
        let comp_id = ui.make_persistent_id("xyz_composer_input");
        let focused = ctx.memory(|m| m.has_focus(comp_id));
        let composer_shadow = egui::Shadow {
            offset: [0, 4],
            blur: if p.is_dark { 18 } else { 14 },
            spread: 0,
            color: if p.is_dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 110)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 16)
            },
        };
        let comp_frame = Frame::NONE
            .fill(p.card)
            .corner_radius(CornerRadius::same(16))
            .shadow(composer_shadow)
            .stroke(Stroke::new(
                if focused { 1.4_f32 } else { 1.0_f32 },
                if focused { p.accent } else { p.border_strong },
            ))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    let hint = tr(self.ui_lang, "comp.hint");
                    let can_enter_send = !self.chat_input.trim().is_empty() || !self.pending_images.is_empty();
                    let enter_send = focused
                        && can_enter_send
                        && ctx.input_mut(|i| {
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                                || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                        });
                    let te = ui.add(
                        egui::TextEdit::multiline(&mut self.chat_input)
                            .id(comp_id)
                            .frame(false)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text(RichText::new(hint).color(p.fg_subtle)),
                    );
                    let ctrl_enter = enter_send
                        || (te.has_focus()
                            && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)));

                    // Debounced quiet draft save (600ms pause -> 0 disk writes while typing!)
                    if self.chat_input != self.last_saved_draft {
                        let dirty_at = *self.draft_dirty_since.get_or_insert_with(std::time::Instant::now);
                        if dirty_at.elapsed() >= std::time::Duration::from_millis(600) {
                            self.last_saved_draft = self.chat_input.clone();
                            self.draft_dirty_since = None;
                            let _ = self.orch.store.set_meta_quiet("ui_chat_draft", &self.last_saved_draft);
                        }
                    } else {
                        self.draft_dirty_since = None;
                    }

                    ui.add_space(5.0);
                    hairline_divider(ui, p);
                    ui.add_space(5.0);
                    self.render_composer_bottom_bar(ui, ctx, p, is_busy, ctrl_enter);
                });
            });
        if focused {
            ui.painter().rect_stroke(
                comp_frame.response.rect.expand(2.0),
                CornerRadius::same(18),
                Stroke::new(2.5_f32, p.accent.gamma_multiply(0.18)),
                egui::StrokeKind::Outside,
            );
        }
    }

    fn render_composer_bottom_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
        is_busy: bool,
        ctrl_enter: bool,
    ) {
        let total_bar_w = ui.available_width();
        let compact_bar = total_bar_w < 430.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if compact_bar { 4.0 } else { 6.0 };
            ui.spacing_mut().button_padding = Vec2::new(if compact_bar { 4.5 } else { 6.0 }, 3.0);

            // 1. Compact `+` attach toggle
            if composer_quiet_pill(ui, p, "+", self.show_composer_attach, 13.0)
                .on_hover_text("附加图片、剪贴板截图、屏幕截屏或派发隔离任务")
                .clicked()
            {
                self.open_exclusive_composer_popover("attach");
            }

            // 2. Model Switcher (reads from zero-SQLite frame cache!)
            let drivers = self.orch.cli_drivers.lock().map(|d| d.clone()).unwrap_or_default();
            let all_provs = self.frame_cache.providers.clone();
            let active_prov = all_provs.iter().find(|x| x.is_default).or_else(|| all_provs.first());
            let lang = self.ui_lang;
            let active_model = active_prov
                .map(|x| truncate_chars(&x.default_model, if compact_bar { 10 } else { 14 }))
                .unwrap_or_else(|| tr(lang, "comp.model").into());
            let active_prov_id = active_prov.map(|x| x.id.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("xyz_model_combo")
                .width(if compact_bar { 82.0 } else { 108.0 })
                .selected_text(
                    RichText::new(if self.selected_cli.is_empty() {
                        active_model
                    } else {
                        format!("CLI:{}", self.selected_cli)
                    })
                    .color(p.fg)
                    .size(11.2),
                )
                .show_ui(ui, |ui| {
                    if all_provs.is_empty() {
                        if ui.selectable_label(self.selected_cli.is_empty(), "去配置模型 API Key...").clicked() {
                            self.selected_cli.clear();
                            self.tab = MainTab::Providers;
                        }
                    } else {
                        for pr in &all_provs {
                            let sel = self.selected_cli.is_empty() && pr.id == active_prov_id;
                            if ui.selectable_label(sel, format!("{} · {}", pr.name, pr.default_model)).clicked() {
                                self.selected_cli.clear();
                                let _ = self.orch.set_default_provider(&pr.id);
                                self.set_toast(format!("已切换主力模型：{} ({})", pr.name, pr.default_model));
                            }
                        }
                    }
                    for d in drivers.iter().filter(|d| d.installed) {
                        ui.selectable_value(&mut self.selected_cli, d.id.clone(), format!("CLI: {}", d.name));
                    }
                    ui.separator();
                    if ui.button("⚙ 管理模型与本机 CLI...").clicked() {
                        self.tab = MainTab::Providers;
                    }
                });

            let bar_w = ui.available_width();
            // 3. Direct First-Class Selectors: Custom Thinking Intensity + Permission Level right beside Model!
            let cur_effort = self.orch.reasoning_effort();
            let cur_perm = self.orch.permission_level();
            let cur_spec = self.orch.default_compute_spec();
            let cur_steps = self.orch.max_agent_steps();
            let pii_on = self.orch.pii_shield_enabled();

            // 3a. Custom Thinking / Reasoning Intensity Picker (关闭/自动/轻量/标准/深度/极限)
            ui.menu_button(
                RichText::new(format!("{}:{} ▾", tr(lang, "comp.think"), cur_effort.short_label()))
                    .color(if cur_effort == ReasoningEffort::Auto { p.fg_muted } else { p.accent_fg })
                    .size(10.8),
                |ui| {
                    ui.set_min_width(210.0);
                    ui.label(RichText::new("模型思考强度（实时生效）").color(p.fg_subtle).size(10.4));
                    ui.separator();
                    for eff in ReasoningEffort::all() {
                        let sel = *eff == cur_effort;
                        let lbl = format!("{} {} — {}", if sel { "●" } else { "○" }, eff.short_label(), eff.desc());
                        if ui.selectable_label(sel, RichText::new(lbl).size(11.0)).clicked() {
                            let _ = self.orch.set_reasoning_effort(*eff);
                            self.set_toast(format!("模型思考强度已设为：{}（{}）", eff.short_label(), eff.desc()));
                            ui.close_menu();
                        }
                    }
                },
            )
            .response
            .on_hover_text("自定义模型思考强度（关闭极速 / 自动 / 轻量 / 标准 / 深度 / 极限）");

            // 3b. Direct Permission Picker (默认工作区 / 完全权限 / 仅只读)
            let perm_col = match cur_perm {
                PermissionLevel::FullAccess => p.warning_fg,
                PermissionLevel::ReadOnly => p.accent_fg,
                PermissionLevel::WorkspaceDefault => p.fg_muted,
            };
            ui.menu_button(
                RichText::new(format!("{} ▾", cur_perm.short_label()))
                    .color(perm_col)
                    .size(10.8),
                |ui| {
                    ui.set_min_width(236.0);
                    ui.label(RichText::new("执行权限范围（实时生效）").color(p.fg_subtle).size(10.4));
                    ui.separator();
                    for lvl in PermissionLevel::all() {
                        let sel = *lvl == cur_perm;
                        let lbl = format!("{} {}", if sel { "●" } else { "○" }, lvl.label());
                        if ui
                            .selectable_label(sel, RichText::new(lbl).strong().size(11.2))
                            .on_hover_text(lvl.desc())
                            .clicked()
                        {
                            let _ = self.orch.set_permission_level(*lvl);
                            self.set_toast(format!("执行权限已切换：{} — {}", lvl.label(), lvl.desc()));
                            ui.close_menu();
                        }
                        ui.label(RichText::new(format!("   {}", lvl.desc())).color(p.fg_subtle).size(10.0));
                        ui.add_space(2.0);
                    }
                },
            )
            .response
            .on_hover_text(format!("当前执行权限：{}（{}）", cur_perm.label(), cur_perm.desc()));

            if (pii_on || bar_w > 340.0)
                && composer_quiet_pill(
                    ui,
                    p,
                    &if pii_on {
                        format!("{}●", tr(lang, "comp.pii"))
                    } else {
                        tr(lang, "comp.pii").to_string()
                    },
                    pii_on || self.show_pii_popover,
                    10.6,
                )
                .on_hover_text("开关本地隐私脱敏护盾（发送前自动替换为占位符）")
                .clicked()
            {
                self.open_exclusive_composer_popover("pii");
            }

            ui.menu_button(RichText::new("⋯").color(p.fg_muted).strong().size(11.6), |ui| {
                ui.label(RichText::new("高级执行参数").color(p.fg_subtle).size(10.4));
                if ui.button(format!("算力档位：{}（切换）", cur_spec.profile.label())).clicked() {
                    let next_prof = match cur_spec.profile {
                        ComputeProfile::FsDirect => ComputeProfile::LocalShell,
                        ComputeProfile::LocalShell => ComputeProfile::IsolatedWorktree,
                        ComputeProfile::IsolatedWorktree => ComputeProfile::RemoteSshGpu,
                        ComputeProfile::RemoteSshGpu => ComputeProfile::FsDirect,
                    };
                    let next_spec = ComputeSpec {
                        profile: next_prof,
                        remote_target: cur_spec.remote_target.clone(),
                        ssh_jump_host: cur_spec.ssh_jump_host.clone(),
                        gpu_required: next_prof == ComputeProfile::RemoteSshGpu,
                    };
                    let _ = self.orch.set_default_compute_spec(&next_spec);
                    self.set_toast(format!("算力档位已切换为：{}", next_prof.label()));
                    ui.close_menu();
                }
                if ui.button(format!("最大自主步数：{} 步（切换）", cur_steps)).clicked() {
                    let next_steps = match cur_steps {
                        0..=15 => 25,
                        16..=25 => 40,
                        26..=40 => 60,
                        _ => 15,
                    };
                    let _ = self.orch.set_max_agent_steps(next_steps);
                    self.set_toast(format!("每轮最大自主步数已设为：{} 步", next_steps));
                    ui.close_menu();
                }
                if !pii_on && bar_w <= 340.0 && ui.button("隐私脱敏护盾设置").clicked() {
                    self.open_exclusive_composer_popover("pii");
                    ui.close_menu();
                }
            });
            ui.add_space(4.0);

            // 4. Right-Aligned Actions: Send/Stop · Mode · Lens · Dynamic Domain Vocab
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let has_text = !self.chat_input.trim().is_empty();
                if is_busy {
                    let (stop_r, stop_resp) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
                    if stop_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let pnt = ui.painter();
                    let stop_bg = if stop_resp.hovered() { p.danger } else { p.danger_surface };
                    let stop_fg = if stop_resp.hovered() { Color32::WHITE } else { p.danger_fg };
                    pnt.circle_filled(stop_r.center(), 14.0, stop_bg);
                    pnt.circle_stroke(stop_r.center(), 13.5, Stroke::new(1.0_f32, p.danger.gamma_multiply(0.55)));
                    pnt.rect_filled(
                        egui::Rect::from_center_size(stop_r.center(), Vec2::splat(8.5)),
                        CornerRadius::same(2),
                        stop_fg,
                    );
                    if stop_resp.on_hover_text("立即安全中止当前生成（快捷键 Esc）").clicked() {
                        self.orch.cancel_coordinator_turn();
                        self.set_toast("已发送停止信号，正在安全收尾本轮生成…");
                    }
                    let steer_cnt = self.orch.pending_steer_count();
                    let steer_lbl = if steer_cnt > 0 { format!("插话({})", steer_cnt) } else { "插话".into() };
                    if btn_accent(ui, p, &steer_lbl)
                        .on_hover_text("中途纠偏 (Enter-Steer)：不中断当前运行，在下一个工具边界立即注入你的修正指令！")
                        .clicked()
                        || (has_text && ctrl_enter)
                    {
                        if has_text {
                            let text = std::mem::take(&mut self.chat_input);
                            let n = self.orch.push_steer(&text);
                            self.set_toast(format!("已注入中途纠偏 (Steer #{})，将在下一工具步自动生效！", n));
                        }
                    }
                    if has_text
                        && btn_secondary(ui, p, "+1")
                            .on_hover_text("不等本轮结束，挂入本轮绿灯后的自动连招队列")
                            .clicked()
                    {
                        let text = std::mem::take(&mut self.chat_input);
                        match self.orch.enqueue_speculative_move("coordinator", MoveCondition::OnSuccess, &text) {
                            Ok(mv) => self.set_toast(format!("已预排主线 Step +{}，本轮绿灯后 0 秒自动衔接！", mv.step_order)),
                            Err(e) => self.set_toast(format!("预排失败: {}", e)),
                        }
                    }
                } else {
                    let can_send = has_text || !self.pending_images.is_empty();
                    let clicked = chrome_send_circle_btn(ui, p, can_send).clicked();
                    if can_send && (clicked || ctrl_enter) {
                        let mut text = std::mem::take(&mut self.chat_input);
                        if text.trim().is_empty() && !self.pending_images.is_empty() {
                            text = "请分析这张图片的内容并指出关键问题或可执行建议。".into();
                        }
                        if !self.try_run_slash_command(&text, ctx) {
                            if all_provs.is_empty() && self.selected_cli.is_empty() {
                                // Zero-Friction Draft Preservation: keep prompt & open quick-connect form!
                                self.pending_send_after_key = Some(text.clone());
                                self.chat_input = text;
                                self.show_byok_quick_form = true;
                                self.set_toast("已暂存你的问题，填入 API Key 或启用本机模型后将自动发出");
                            } else {
                                self.chat_scroll_pinned_bottom = true;
                                self.send_chat_async(text, ctx);
                            }
                        }
                    }
                }

                // Mode toggle
                let cur_mode = self.orch.mode();
                let mode_lbl = if cur_mode == InteractionMode::Steward {
                    tr(lang, "comp.steward")
                } else {
                    tr(lang, "comp.direct")
                };
                let mode_col = if cur_mode == InteractionMode::Steward { Some(p.warning_fg) } else { None };
                if chrome_icon_action(ui, p, NavIcon::Shield, mode_lbl, mode_col)
                    .on_hover_text("切换：常驻管家（自动拆单隔离） / 单线直聊（零开销快答）")
                    .clicked()
                {
                    let next = if cur_mode == InteractionMode::Steward {
                        InteractionMode::Direct
                    } else {
                        InteractionMode::Steward
                    };
                    let _ = self.orch.set_mode(next);
                    self.set_toast(if next == InteractionMode::Direct {
                        "已切换：单线直聊（零开销直答）"
                    } else {
                        "已切换：常驻管家（支持后台拆单隔离）"
                    });
                }

                // Cognitive Lens Button
                let lens_st = self.orch.active_cognitive_lenses();
                let custom_ls = self.orch.list_custom_lenses();
                let turn_name = lens_st
                    .turn_lens
                    .as_deref()
                    .and_then(|id| focusdeck_core::cognitive_lens::resolve_any_lens(id, &custom_ls))
                    .map(|(_, n, _, _)| n);
                let base_name = lens_st
                    .base_lens
                    .as_deref()
                    .and_then(|id| focusdeck_core::cognitive_lens::resolve_any_lens(id, &custom_ls))
                    .map(|(_, n, _, _)| n);
                let has_any_lens = turn_name.is_some() || base_name.is_some();
                let lens_btn_lbl = match (&turn_name, &base_name) {
                    (Some(t), Some(b)) if t != b => format!("✦ {} +1 ▾", truncate_chars(t, 4)),
                    (Some(t), _) => format!("✦ {} ▾", truncate_chars(t, 5)),
                    (None, Some(b)) => format!("✦ {} ▾", truncate_chars(b, 5)),
                    (None, None) => tr(lang, "comp.lens").into(),
                };
                if composer_quiet_pill(ui, p, &lens_btn_lbl, self.show_composer_lenses || has_any_lens, 11.0)
                    .on_hover_text("直接在对话框选择 9 大经典思维法、黄金搭档、记复利或做消融体检")
                    .clicked()
                {
                    self.open_exclusive_composer_popover("lenses");
                }

                // Dynamic Profession Pro-Vocabulary Button (auto-sanitizes stale cross-profession IDs!)
                let vocab_kit = self.orch.active_domain_vocab();
                self.vocab_selected_ids.retain(|id| vocab_kit.find_item(id).is_some());
                let v_sel_n = self.vocab_selected_ids.len();
                let vocab_lbl = if v_sel_n > 0 {
                    format!("◈ {}({})", vocab_kit.button_label, v_sel_n)
                } else {
                    format!("◈ {} ▾", vocab_kit.button_label)
                };
                if composer_quiet_pill(ui, p, &vocab_lbl, self.show_composer_vocab || v_sel_n > 0, 11.0)
                    .on_hover_text(format!("{}（随当前职业自动切换，附带线框图解与大白话说明）", vocab_kit.title))
                    .clicked()
                {
                    self.open_exclusive_composer_popover("vocab");
                }
            });
        });
    }

    fn render_composer_telemetry_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.add_space(4.0);
        let spd = self.frame_cache.speed_snap.clone();
        let used_s = focusdeck_core::types::format_compact_tokens(spd.context_tokens);
        let win_s = focusdeck_core::types::format_compact_tokens(spd.context_window);
        let ctx_col = if spd.context_pct >= 85 {
            p.danger_fg
        } else if spd.context_pct >= 60 {
            p.warning_fg
        } else {
            p.fg_subtle
        };
        let tps_lbl = if spd.is_live && spd.tps > 0.0 {
            format!("⚡ 输出 {:.1} tok/s", spd.tps)
        } else if spd.tps > 0.0 {
            format!("输出 {:.1} tok/s", spd.tps)
        } else {
            "输出 -- tok/s".into()
        };
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.x = 7.0;
            ui.label(
                RichText::new(tps_lbl)
                    .monospace()
                    .color(if spd.is_live { p.accent_fg } else { p.fg_subtle })
                    .size(10.4),
            );
            ui.label(RichText::new("·").color(p.border_strong).size(10.4));
            ui.label(
                RichText::new(format!("上下文 {} / {} ({}%)", used_s, win_s, spd.context_pct))
                    .monospace()
                    .color(ctx_col)
                    .size(10.4),
            )
            .on_hover_text(format!(
                "当前活跃上下文：约 {} Token / 有效窗口 {} Token（{} 条活跃消息）",
                spd.context_tokens, spd.context_window, spd.active_messages
            ));
            if spd.cache_hit_pct > 0 {
                ui.label(RichText::new("·").color(p.border_strong).size(10.4));
                ui.label(
                    RichText::new(format!("缓存 {}%", spd.cache_hit_pct))
                        .monospace()
                        .color(p.success_fg)
                        .size(10.4),
                );
            }
            if spd.last_completion_tokens > 0 && ui.available_width() > 200.0 {
                ui.label(RichText::new("·").color(p.border_strong).size(10.4));
                ui.label(
                    RichText::new(format!(
                        "产出 {} tok · {:.1}s",
                        focusdeck_core::types::format_compact_tokens(spd.last_completion_tokens),
                        spd.last_duration_ms as f64 / 1000.0
                    ))
                    .monospace()
                    .color(p.fg_subtle)
                    .size(10.4),
                );
            }
            if ui.available_width() > 220.0 {
                let eff_s = self.orch.reasoning_effort().label();
                let perm_s = self.orch.permission_level().short_label();
                let prof_s = match self.orch.default_compute_spec().profile {
                    ComputeProfile::FsDirect => "L0直连",
                    ComputeProfile::LocalShell => "L1终端",
                    ComputeProfile::IsolatedWorktree => "L2隔离",
                    ComputeProfile::RemoteSshGpu => "L3远端",
                };
                ui.label(RichText::new("·").color(p.border_strong).size(10.4));
                ui.label(
                    RichText::new(format!("{} · {} · {} · {}步", eff_s, perm_s, prof_s, self.orch.max_agent_steps()))
                        .color(p.fg_subtle)
                        .size(10.2),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(6.0);
                if spd.context_pct >= 60 {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("压缩上下文").color(p.warning_fg).size(10.2))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        let n = self.orch.store.soft_compact(focusdeck_core::types::COORDINATOR_SESSION_ID, 10);
                        self.set_toast(format!("已执行上下文软压：折叠 {} 条早期消息", n));
                    }
                } else if ui.available_width() > 120.0 {
                    ui.label(
                        RichText::new(format!("{} 条活跃对话", spd.active_messages))
                            .color(p.fg_subtle)
                            .size(10.2),
                    );
                }
            });
        });
    }
}
