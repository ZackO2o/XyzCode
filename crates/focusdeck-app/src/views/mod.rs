//! XyzCode 4-Column Shell Orchestration (`eframe::App::update`) & View Module Tree.

mod bank;
mod chat;
mod chat_composer;
mod chat_messages;
mod chat_terminal;
mod cockpit;
mod cockpit_l2;
mod cognitive_lenses_ui;
mod diff;
mod domain_vocab_ui;
mod epistemic_brain;
mod github_radar_ui;
mod goldmines;
mod hybrid_review_ui;
mod inspector;
mod mind_read_ui;
mod notify;
mod plugins;
mod providers;
mod security_gateway;
mod sidebar;
mod workflows;

use crate::state::{FocusDeckApp, InspectorTab, LeftPaneMode, MainTab};
use crate::theme::Palette;
use crate::widgets::{
    app_rail_icon_btn, btn_ghost, btn_primary_kbd, btn_secondary, floating_toast_with_progress,
    hairline_divider, chrome_pane_tab, pill_badge, NavIcon, Tone,
};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Margin, Stroke, Vec2};
use focusdeck_core::tools::{desktop::paste_clipboard_image_attachment, load_image_attachment};
use focusdeck_core::types::Task;
use std::sync::atomic::Ordering;
impl eframe::App for FocusDeckApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette.shell.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let _rt_guard = self.rt.enter();
        if self.bg_workspace_reset_needed.swap(false, Ordering::SeqCst) {
            self.bg_refresh_needed.store(false, Ordering::SeqCst);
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
            self.refresh_workspace_views_async(ctx);
        } else if self.bg_refresh_needed.swap(false, Ordering::SeqCst) {
            self.refresh_workspace_views_async(ctx);
        }
        if let Ok(mut slot) = self.startup_bg_slot.lock() {
            if let Some(probe) = slot.take() {
                self.diff_cache = probe.diff_cache;
                self.file_entries = probe.file_entries;
                self.worktrees = probe.worktrees;
                self.flat_files = probe.flat_files;
                self.rules_report = probe.rules_report;
                self.startup_ready_sources = probe.ready_sources;
                self.discovered_repos = probe.discovered_repos;
                self.local_skills_cache = probe.local_skills;
            }
        }
        if let Ok(mut slot) = self.bg_pr_draft_ready.lock() {
            if let Some(draft) = slot.take() {
                self.pr_draft_modal = Some(draft);
            }
        }
        self.poll_github_radar_background(ctx);
        // Quiet 30s scheduled pet task Catch-Up poll (0% idle CPU!)
        let sched_due_poll = self
            .last_sched_poll
            .map(|t| t.elapsed() >= std::time::Duration::from_secs(30))
            .unwrap_or(true);
        if sched_due_poll {
            self.last_sched_poll = Some(std::time::Instant::now());
            let ran = self.orch.poll_due_scheduled_pet_tasks();
            if let Some(first_msg) = ran.into_iter().next() {
                self.set_toast(first_msg);
            }
        }
        let p = self.palette;
        let is_busy = self.orch.coordinator_busy.load(Ordering::SeqCst);
        self.sync_frame_cache(is_busy);
        let tasks = self.frame_cache.tasks.clone();
        let active_workers = tasks.iter().filter(|t| t.status.is_active()).count();
        let unread_l2 = self.frame_cache.unread_l2.clone();
        let providers = self.frame_cache.providers.clone();
        let channels = self.frame_cache.channels.clone();
        let roi = self.frame_cache.roi.clone();

        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.show_dispatch_modal = !self.show_dispatch_modal;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::P)) {
            if self.show_cmd_palette {
                self.show_cmd_palette = false;
            } else {
                self.open_command_palette();
            }
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
            self.sidebar_open = !self.sidebar_open;
            self.save_ui_prefs();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Backslash)) {
            self.tab = MainTab::Chat;
            self.split_diff_open = !self.split_diff_open;
            self.save_ui_prefs();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::J)) {
            self.tab = MainTab::Chat;
            self.left_pane_mode = if self.left_pane_mode == LeftPaneMode::Chat {
                LeftPaneMode::Terminal
            } else {
                LeftPaneMode::Chat
            };
        }
        if ctx.input(|i| i.modifiers.command) {
            // Ctrl+1..5 aligned 1:1 with the 5 App Rail top-level pillars; Ctrl+6..9 direct power shortcuts
            if ctx.input(|i| i.key_pressed(egui::Key::Num1)) { self.tab = MainTab::Chat; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num2)) { self.tab = MainTab::Cockpit; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num3)) { self.tab = MainTab::Bank; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num4)) { self.tab = MainTab::Notify; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num5)) { self.tab = MainTab::Providers; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num6)) { self.tab = MainTab::Plugins; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num7)) { self.tab = MainTab::Workers; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num8)) { self.tab = MainTab::Workflows; }
            if ctx.input(|i| i.key_pressed(egui::Key::Num9)) { self.tab = MainTab::Gateway; }
        }
        // Ctrl+Shift+S: SnapShots 1-keystroke foreground window screenshot + app/title context into draft!
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::S)) {
            match focusdeck_core::t3_powerpack::capture_active_window_snapshot(&self.orch.workspace_dir()) {
                Ok(cap) => {
                    self.pending_images.push(cap.image);
                    self.chat_input
                        .insert_str(0, &format!("[SnapShot · {} — {}]\n", cap.app_name, cap.window_title));
                    self.tab = MainTab::Chat;
                    self.set_toast(format!("已通过 Ctrl+Shift+S 截窗：{} ({})", cap.app_name, cap.window_title));
                }
                Err(e) => self.set_toast(format!("截窗失败: {}", e)),
            }
        }
        // Ctrl+Shift+V: 1-keystroke paste clipboard image straight into Vision context
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::V)) {
            match paste_clipboard_image_attachment(&self.orch.workspace_dir()) {
                Ok(att) => {
                    self.set_toast(format!("已通过 Ctrl+Shift+V 贴图：{}x{}", att.width, att.height));
                    self.pending_images.push(att);
                    self.tab = MainTab::Chat;
                }
                Err(e) => self.set_toast(e),
            }
        }
        // Layered single-step Esc dismissal: topmost modal -> composer popover / side drawer -> cancel live generation!
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.show_first_run_setup {
                self.complete_first_run_setup();
            } else if self.show_update_modal {
                self.show_update_modal = false;
            } else if self.show_appearance_popover {
                self.show_appearance_popover = false;
            } else if self.show_cmd_palette {
                self.show_cmd_palette = false;
            } else if self.plugin_pending_risk.is_some() {
                self.plugin_pending_risk = None;
                self.plugin_pending_queue.clear();
            } else if self.show_intent_launchpad {
                self.show_intent_launchpad = false;
            } else if self.show_dispatch_modal {
                self.show_dispatch_modal = false;
            } else if self.show_worktree_modal {
                self.show_worktree_modal = false;
            } else if self.digest_modal.is_some() {
                self.digest_modal = None;
            } else if self.pr_draft_modal.is_some() {
                self.pr_draft_modal = None;
            } else if self.repo_map_modal.is_some() {
                self.repo_map_modal = None;
            } else if self.artifact_reader_modal.is_some() {
                self.artifact_reader_modal = None;
                self.artifact_comment_target = None;
                self.artifact_comment_draft.clear();
                self.artifact_inline_comments.clear();
            } else if self.show_companion_adopt {
                self.show_companion_adopt = false;
            } else if self.show_companion_hall {
                self.show_companion_hall = false;
            } else if self.show_composer_attach
                || self.show_composer_lenses
                || self.show_composer_vocab
                || self.show_pii_popover
            {
                self.close_all_composer_popovers();
            } else if self.show_side_drawer {
                self.show_side_drawer = false;
            } else if is_busy {
                self.orch.cancel_coordinator_turn();
                self.set_toast("已按 Esc 停止当前生成，正在安全收尾…");
            }
        }

        // Alt+1 / Alt+2 / Alt+3: Oracle 3.0 1-keystroke "猜你下一招" enqueue/prefill!
        if ctx.input(|i| i.modifiers.alt && !i.modifiers.command) {
            let pick = if ctx.input(|i| i.key_pressed(egui::Key::Num1)) {
                Some(0usize)
            } else if ctx.input(|i| i.key_pressed(egui::Key::Num2)) {
                Some(1)
            } else if ctx.input(|i| i.key_pressed(egui::Key::Num3)) {
                Some(2)
            } else {
                None
            };
            if let Some(idx) = pick {
                let prof = self.orch.resolved_profession();
                if let Some((lbl, prompt_txt)) = prof.next_moves.get(idx) {
                    self.orch.record_mind_graph_next_move(lbl);
                    if is_busy {
                        if let Ok(mv) = self.orch.enqueue_speculative_move(
                            "coordinator",
                            focusdeck_core::oracle::MoveCondition::OnSuccess,
                            prompt_txt,
                        ) {
                            self.set_toast(format!("Alt+{} 已预排 Step +{}「{}」", idx + 1, mv.step_order, lbl));
                        }
                    } else {
                        self.chat_input = prompt_txt.clone();
                        self.tab = MainTab::Chat;
                        self.set_toast(format!("Alt+{} 已填入预判招式「{}」", idx + 1, lbl));
                    }
                }
            }
        }
        // Native Drag-and-Drop: drop folder -> switch workspace, drop image -> Vision,
        // drop .docx/.csv/.tsv/.srt/.vtt -> Pure-Rust Universal Document Parser + Mind-Read!
        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
        for df in dropped_files {
            if let Some(path) = df.path {
                if path.is_dir() {
                    if self.orch.set_workspace_dir(&path).is_ok() {
                        self.reset_workspace_view_state();
                        let bname = path
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        self.set_toast(format!("已拖入切换工作区：{}", bname));
                    }
                } else {
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
                        match load_image_attachment(&path, None) {
                            Ok(att) => {
                                self.set_toast(format!("已拖入视觉图像：{} ({}x{})", att.label, att.width, att.height));
                                self.pending_images.push(att);
                                self.tab = MainTab::Chat;
                            }
                            Err(e) => self.set_toast(e),
                        }
                    } else if matches!(ext.as_str(), "docx" | "csv" | "tsv" | "srt" | "vtt") {
                        match self.orch.parse_dropped_document(&path) {
                            Ok(doc) => {
                                if !self.dropped_doc_names.contains(&doc.filename) {
                                    self.dropped_doc_names.push(doc.filename.clone());
                                }
                                if ext == "docx" && self.redline_old_text.trim().is_empty() {
                                    self.redline_old_text = doc.content.clone();
                                    self.right_canvas_mode = focusdeck_core::professions::WorkspaceCanvasKind::RedlineDoc;
                                }
                                let block = format!(
                                    "\n[拖入专业资料 · {} ({})]\n{}\n",
                                    doc.filename, doc.format_label, doc.content
                                );
                                self.chat_input.push_str(&block);
                                self.tab = MainTab::Chat;
                                self.set_toast(format!("{} — 读心引擎已就绪", doc.summary));
                            }
                            Err(e) => self.set_toast(e),
                        }
                    } else {
                        let ws_root = self.orch.workspace_dir();
                        let canon_root = std::fs::canonicalize(&ws_root).unwrap_or(ws_root);
                        let canon_file = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                        if let Ok(rel) = canon_file.strip_prefix(&canon_root) {
                            let rel_s = rel.to_string_lossy().replace('\\', "/");
                            if !self.chat_input.is_empty() && !self.chat_input.ends_with(' ') && !self.chat_input.ends_with('\n') {
                                self.chat_input.push(' ');
                            }
                            self.chat_input.push_str(&format!("@{} ", rel_s));
                            self.tab = MainTab::Chat;
                            self.set_toast(format!("已拖入引用文件：@{}", rel_s));
                        } else {
                            self.set_toast("支持拖入：工作区代码文件、DOCX/CSV/SRT 资料、图片或项目文件夹");
                        }
                    }
                }
            }
        }
        if is_busy || active_workers > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
        }
        let wellness = self.orch.tick_wellness();

        // Optional deterministic GPU snapshot hook
        if let Some(out_path) = self.snapshot_out.clone() {
            let mut captured = false;
            ctx.input(|i| {
                for ev in &i.raw.events {
                    if let egui::Event::Screenshot { image, .. } = ev {
                        let raw: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                        let _ = image::save_buffer(
                            &out_path,
                            &raw,
                            image.size[0] as u32,
                            image.size[1] as u32,
                            image::ColorType::Rgba8,
                        );
                        captured = true;
                    }
                }
            });
            if captured {
                self.snapshot_out = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.snapshot_frame += 1;
                if self.snapshot_frame == 4 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                }
                ctx.request_repaint();
            }
        }

        self.render_app_rail(ctx, &p, &unread_l2, active_workers, &providers);
        self.render_sidebar(ctx, &p, is_busy, &unread_l2, active_workers, &tasks, &providers, &channels, &roi);
        // ====================================================================
        // COLUMN 4: 244px XYZCODE RIGHT INSPECTOR (Changes Files List / Tree / Terminal / Memory)
        // ====================================================================
        if self.inspector_open {
            egui::SidePanel::right("xyz_right_inspector")
                .resizable(true)
                .show_separator_line(false)
                .default_width(248.0)
                .min_width(210.0)
                .max_width(420.0)
                .frame(
                    Frame::NONE
                        .fill(p.shell)
                        .inner_margin(Margin { left: 8, right: 10, top: 6, bottom: 8 }),
                )
                .show(ctx, |ui| {
                    // Top 36px Icon Tab Strip (top-right inspector icons)
                    ui.allocate_ui(Vec2::new(ui.available_width(), 32.0), |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if app_rail_icon_btn(ui, &p, NavIcon::GitBranch, "变更文件 (Git Changes)", self.inspector_tab == InspectorTab::Changes, None) {
                                self.inspector_tab = InspectorTab::Changes;
                            }
                            if app_rail_icon_btn(ui, &p, NavIcon::Folder, "项目文件 & 隐式快照", self.inspector_tab == InspectorTab::FilesAndCkpt, None) {
                                self.inspector_tab = InspectorTab::FilesAndCkpt;
                            }
                            if app_rail_icon_btn(ui, &p, NavIcon::Terminal, "内嵌终端", self.inspector_tab == InspectorTab::Terminal, None) {
                                self.inspector_tab = InspectorTab::Terminal;
                            }
                            if app_rail_icon_btn(ui, &p, NavIcon::Brain, "SQLite FTS5 记忆 · 账本 · 墓碑", self.inspector_tab == InspectorTab::Memory, None) {
                                self.inspector_tab = InspectorTab::Memory;
                            }
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, &p, "›").on_hover_text("收起右侧检查器").clicked() {
                                    self.inspector_open = false;
                                    self.save_ui_prefs();
                                }
                            });
                        });
                    });
                    hairline_divider(ui, &p);
                    ui.add_space(8.0);
                    self.render_inspector(ui, &p);
                });
        }

        // ====================================================================
        // COLUMN 3: FLOATING ROUNDED MATTE WORKSPACE CARD (Shell Inset)
        // ====================================================================
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(p.shell)
                    .inner_margin(Margin { left: 2, right: 2, top: 6, bottom: 6 }),
            )
            .show(ctx, |ui| {
                // Calm physical floating workspace canvas (harmonized 14px concentric radius + whisper shadow)
                let card_rect = ui.available_rect_before_wrap();
                let canvas_shadow = egui::Shadow {
                    offset: [0, 2],
                    blur: 12,
                    spread: 0,
                    color: if p.is_dark {
                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 64)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(15, 23, 42, 10)
                    },
                };
                Frame::NONE
                    .fill(p.canvas)
                    .corner_radius(CornerRadius::same(14))
                    .shadow(canvas_shadow)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .show(ui, |ui| {
                        ui.set_min_size(card_rect.size());
                        // Calm, restrained single-line human-rhythm wellness care strip (0px when idle!)
                        if let Some(ref wp) = wellness.active_prompt {
                            let tone = if wp.is_late_night { Tone::Warning } else { Tone::Success };
                            let (bg, fg) = tone.colors(&p);
                            Frame::NONE
                                .fill(bg)
                                .corner_radius(CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 })
                                .inner_margin(Margin::symmetric(14, 7))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                                        pill_badge(ui, &p, &wp.badge, tone);
                                        ui.label(
                                            egui::RichText::new(&wp.message)
                                                .color(fg)
                                                .size(11.8),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if btn_ghost(ui, &p, "今日静默")
                                                .on_hover_text("今天不再弹出作息提醒")
                                                .clicked()
                                            {
                                                self.orch.mute_wellness_today();
                                                self.set_toast("今天已静音作息提醒，注意劳逸结合");
                                            }
                                            if btn_ghost(ui, &p, "30m 后提醒").clicked() {
                                                self.orch.snooze_wellness(30);
                                                self.set_toast("好的，30 分钟后再轻轻提醒你");
                                            }
                                            if btn_secondary(ui, &p, "我去活动一下").clicked() {
                                                let msg = self.orch.take_wellness_break();
                                                self.set_toast(msg);
                                            }
                                        });
                                    });
                                });
                            hairline_divider(ui, &p);
                        }
                        match self.tab {
                            MainTab::Chat => {
                                self.render_split_workspace(
                                    ui,
                                    ctx,
                                    &p,
                                    is_busy,
                                    providers.is_empty(),
                                    &tasks,
                                    unread_l2.len(),
                                );
                            }
                            _ => {
                                self.render_secondary_tab_shell(ui, ctx, &p, &tasks, &unread_l2, &roi);
                            }
                        }
                    });
            });

        // Subtle Frosted Drag-and-Drop Overlay while hovering files over the window
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let pnt = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("xyzcode_drop_overlay"),
            ));
            pnt.rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(13, 148, 136, if p.is_dark { 36 } else { 22 }),
            );
            let pill = egui::Rect::from_center_size(screen.center(), Vec2::new(420.0, 56.0));
            pnt.rect_filled(pill, CornerRadius::same(14), p.card);
            pnt.rect_stroke(pill, CornerRadius::same(14), Stroke::new(1.5_f32, p.accent), egui::StrokeKind::Inside);
            pnt.text(
                pill.center(),
                egui::Align2::CENTER_CENTER,
                "松手导入：文件夹切换工作区 · 图片进视觉识图 · 代码文件自动 @引用",
                egui::FontId::proportional(12.2),
                p.fg,
            );
        }

        // v3.5: 15-second Undo Safety Net floating pill after an L2 Worktree merge
        if let Some((undo_title, rem_secs)) = self.orch.active_l2_merge_undo() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            egui::Area::new(egui::Id::new("xyzcode_l2_undo_bar"))
                .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    Frame::NONE
                        .fill(p.card)
                        .corner_radius(CornerRadius::same(12))
                        .stroke(Stroke::new(1.2_f32, p.orange))
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                pill_badge(ui, &p, &format!("{}s 可反悔", rem_secs), Tone::Orange);
                                ui.label(
                                    egui::RichText::new(format!("已拍板合并「{}」", undo_title))
                                        .color(p.fg)
                                        .strong()
                                        .size(11.8),
                                );
                                if btn_secondary(ui, &p, "↺ 撤销本次合并").clicked() {
                                    self.spawn_bg_io(
                                        ctx,
                                        Some("正在安全回滚刚才的 L2 合并…".into()),
                                        true,
                                        |orch| {
                                            Some(match orch.undo_last_l2_merge() {
                                                Ok(m) => m,
                                                Err(e) => format!("撤销失败: {}", e),
                                            })
                                        },
                                    );
                                }
                                if btn_ghost(ui, &p, "×").clicked() {
                                    if let Ok(mut slot) = self.orch.last_l2_merge_undo.lock() {
                                        *slot = None;
                                    }
                                }
                            });
                        });
                });
        }

        // Floating Bottom-Right Toast with Automatic 4.2s Auto-Dismiss (never stays stuck!)
        let toast_msg = self.toast.lock().ok().and_then(|t| t.clone());
        let timer_id = egui::Id::new("xyzcode_toast_timer");
        if let Some(msg) = toast_msg {
            let now = ctx.input(|i| i.time);
            let shown_at = ctx.data_mut(|d| {
                let prev = d.get_temp::<(String, f64)>(timer_id);
                match prev {
                    Some((ref old_m, t0)) if old_m == &msg => t0,
                    _ => {
                        d.insert_temp(timer_id, (msg.clone(), now));
                        now
                    }
                }
            });
            let elapsed = now - shown_at;
            if elapsed >= 4.2 {
                if let Ok(mut t) = self.toast.lock() {
                    *t = None;
                }
                ctx.data_mut(|d| d.remove::<(String, f64)>(timer_id));
            } else {
                let rem_ratio = ((4.2 - elapsed) / 4.2).clamp(0.0, 1.0) as f32;
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
                if floating_toast_with_progress(ctx, &p, &msg, rem_ratio) {
                    if let Ok(mut t) = self.toast.lock() {
                        *t = None;
                    }
                    ctx.data_mut(|d| d.remove::<(String, f64)>(timer_id));
                }
            }
        } else {
            ctx.data_mut(|d| d.remove::<(String, f64)>(timer_id));
        }

        if self.show_dispatch_modal {
            self.render_dispatch_modal(ctx, &p);
        }

        if self.show_worktree_modal {
            self.render_worktree_modal(ctx, &p);
        }

        if self.show_cmd_palette {
            self.render_command_palette(ctx, &p);
        }

        if self.show_companion_adopt {
            self.render_companion_adopt_modal(ctx, &p);
        }

        if self.show_companion_hall {
            self.render_companion_hall_modal(ctx, &p);
        }

        if self.tab == MainTab::Cockpit {
            self.visited_cockpit_once = true;
        }
        self.render_digest_modal(ctx, &p);
        self.render_pr_draft_modal(ctx, &p);
        self.render_repo_map_modal(ctx, &p);
        self.render_artifact_reader_modal(ctx, &p);
        self.render_intent_launchpad_modal(ctx, &p);
        self.render_plugin_risk_modal(ctx, &p);
        if self.show_appearance_popover {
            self.render_appearance_popover(ctx, &p);
        }
        if self.show_update_modal {
            self.render_update_modal(ctx, &p);
        }
        if self.show_first_run_setup {
            self.render_first_run_setup_modal(ctx, &p);
        }

        // Toggleable Bottom-Right Floating Desktop Electronic Egg Pet (with Micro-Command Popover!)
        self.render_floating_desktop_egg(ctx, &p, active_workers, &unread_l2);
    }
}

impl FocusDeckApp {
    fn render_secondary_tab_shell(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
        tasks: &[Task],
        unread_l2: &[focusdeck_core::types::OutboxItem],
        roi: &focusdeck_core::types::RealRoiSummary,
    ) {
        Frame::NONE
            .fill(p.tab_strip)
            .corner_radius(CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 })
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.allocate_ui(Vec2::new((ui.available_width() - 4.0).max(160.0), 26.0), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if !self.sidebar_open && btn_ghost(ui, p, "›").clicked() {
                            self.sidebar_open = true;
                            self.save_ui_prefs();
                        }
                        if chrome_pane_tab(ui, p, "← 对话", None, false) {
                            self.tab = MainTab::Chat;
                        }

                        let (sep_r, _) = ui.allocate_exact_size(Vec2::new(1.0, 14.0), egui::Sense::hover());
                        ui.painter().line_segment(
                            [egui::pos2(sep_r.center().x, sep_r.top()), egui::pos2(sep_r.center().x, sep_r.bottom())],
                            Stroke::new(1.0_f32, p.divider),
                        );

                        // Pillar-Scoped Clean Segmented Sub-Tab Bar (all 9 modules cleanly organized under 4 secondary pillars!)
                        match self.tab {
                            MainTab::Cockpit | MainTab::Workers | MainTab::Goldmines => {
                                let l2_lbl = if unread_l2.is_empty() {
                                    "拍板与预言机".into()
                                } else {
                                    format!("拍板与预言机 ({})", unread_l2.len())
                                };
                                if chrome_pane_tab(ui, p, &l2_lbl, if unread_l2.is_empty() { None } else { Some(p.orange) }, self.tab == MainTab::Cockpit) {
                                    self.tab = MainTab::Cockpit;
                                }
                                let active_w = tasks.iter().filter(|t| t.status.is_active()).count();
                                let wk_lbl = if active_w > 0 { format!("后台任务池 ({})", active_w) } else { "后台任务池".into() };
                                if chrome_pane_tab(ui, p, &wk_lbl, if active_w > 0 { Some(p.warning) } else { None }, self.tab == MainTab::Workers) {
                                    self.tab = MainTab::Workers;
                                }
                                if chrome_pane_tab(ui, p, "质量与体检", None, self.tab == MainTab::Goldmines) {
                                    self.tab = MainTab::Goldmines;
                                }
                            }
                            MainTab::Bank | MainTab::Workflows => {
                                if chrome_pane_tab(ui, p, "快捷上下文", None, self.tab == MainTab::Bank && !self.bank_show_epistemic && !self.bank_show_lenses) {
                                    self.tab = MainTab::Bank;
                                    self.bank_show_epistemic = false;
                                    self.bank_show_lenses = false;
                                }
                                let active_lenses = self.orch.active_cognitive_lenses();
                                let lens_dot = if active_lenses.base_lens.is_some() || active_lenses.turn_lens.is_some() {
                                    Some(p.accent)
                                } else {
                                    None
                                };
                                if chrome_pane_tab(ui, p, "思维法与复利", lens_dot, self.tab == MainTab::Bank && self.bank_show_lenses) {
                                    self.tab = MainTab::Bank;
                                    self.bank_show_lenses = true;
                                    self.bank_show_epistemic = false;
                                }
                                if chrome_pane_tab(ui, p, "长期记忆大脑", None, self.tab == MainTab::Bank && self.bank_show_epistemic) {
                                    self.tab = MainTab::Bank;
                                    self.bank_show_epistemic = true;
                                    self.bank_show_lenses = false;
                                }
                                if chrome_pane_tab(ui, p, "职业与工作流", None, self.tab == MainTab::Workflows) {
                                    self.tab = MainTab::Workflows;
                                }
                            }
                            MainTab::Notify => {
                                let unread_n = self.orch.unread_notification_count();
                                let gh_n = self.orch.github_actionable_count();
                                let ntf_lbl = if unread_n > 0 { format!("通知箱与渠道 ({})", unread_n) } else { "通知箱与渠道".into() };
                                if chrome_pane_tab(ui, p, &ntf_lbl, if unread_n > 0 { Some(p.orange) } else { None }, !self.notify_show_github) {
                                    self.notify_show_github = false;
                                }
                                let gh_lbl = if gh_n > 0 { format!("GitHub 防漏雷达 ({})", gh_n) } else { "GitHub 防漏雷达".into() };
                                if chrome_pane_tab(ui, p, &gh_lbl, if gh_n > 0 { Some(p.danger) } else { None }, self.notify_show_github) {
                                    self.notify_show_github = true;
                                }
                            }
                            MainTab::Providers | MainTab::Plugins | MainTab::Gateway => {
                                if chrome_pane_tab(ui, p, "模型与本机 CLI", None, self.tab == MainTab::Providers) {
                                    self.tab = MainTab::Providers;
                                }
                                let plg_cnt = self.orch.installed_plugins().len();
                                let plg_lbl = if plg_cnt > 0 {
                                    format!("插件市场 ({})", plg_cnt)
                                } else {
                                    "插件市场".into()
                                };
                                if chrome_pane_tab(ui, p, &plg_lbl, Some(p.accent), self.tab == MainTab::Plugins) {
                                    self.tab = MainTab::Plugins;
                                }
                                if chrome_pane_tab(ui, p, "安全、MCP 与规则", None, self.tab == MainTab::Gateway) {
                                    self.tab = MainTab::Gateway;
                                }
                            }
                            MainTab::Chat => {}
                        }

                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if !self.inspector_open && btn_ghost(ui, p, "Git").on_hover_text("展开右侧 Git 与文件检查器").clicked() {
                                self.inspector_open = true;
                                self.save_ui_prefs();
                            }
                            if matches!(self.tab, MainTab::Cockpit | MainTab::Workers | MainTab::Goldmines) {
                                if btn_primary_kbd(ui, p, "+ 派发任务", Some("Ctrl K"), true).clicked() {
                                    self.show_dispatch_modal = true;
                                }
                            } else if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("⌘P").monospace().color(p.fg_muted).strong().size(10.2),
                                    )
                                    .fill(p.card)
                                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                                    .corner_radius(CornerRadius::same(5)),
                                )
                                .on_hover_text("全局命令面板 (Ctrl+P)")
                                .clicked()
                            {
                                self.open_command_palette();
                            }
                        });
                    });
                });
            });
        hairline_divider(ui, p);

        let avail_w = ui.available_width();
        let avail_h = ui.available_height().max(200.0);
        let max_editorial_w = 1080.0_f32;
        let side_pad = if avail_w > max_editorial_w + 48.0 {
            ((avail_w - max_editorial_w) * 0.5).floor()
        } else {
            24.0
        };
        let content_w = (avail_w - side_pad * 2.0).max(240.0);
        let content_h = (avail_h - 30.0).max(160.0);
        Frame::NONE
            .inner_margin(Margin {
                left: 0,
                right: 0,
                top: 16,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(avail_w, content_h),
                    egui::Layout::left_to_right(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(side_pad);
                        ui.allocate_ui_with_layout(
                            Vec2::new(content_w, content_h),
                            egui::Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_size(Vec2::new(content_w, content_h));
                                ui.set_max_width(content_w);
                                match self.tab {
                                    MainTab::Cockpit => self.render_cockpit_view(ui, ctx, p, tasks, unread_l2, roi),
                                    MainTab::Workers => self.render_workers_view(ui, p, tasks),
                                    MainTab::Goldmines => self.render_goldmines_view(ui, p),
                                    MainTab::Workflows => self.render_workflows_view(ui, p),
                                    MainTab::Notify => self.render_notify_view(ui, ctx, p),
                                    MainTab::Providers => self.render_providers_view(ui, ctx, p),
                                    MainTab::Plugins => self.render_plugins_view(ui, ctx, p),
                                    MainTab::Bank => self.render_bank_view(ui, p),
                                    MainTab::Gateway => self.render_security_gateway_view(ui, ctx, p),
                                    MainTab::Chat => {}
                                }
                            },
                        );
                    },
                );
            });
    }

}
