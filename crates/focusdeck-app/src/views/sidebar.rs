//! Column 1 (44px XyzCode App Rail) and Column 2 (234px Agents & Projects/Worktrees Sidebar).

use crate::i18n::tr;
use crate::state::{FocusDeckApp, InspectorTab, MainTab};
use crate::theme::Palette;
use crate::widgets::{
    app_rail_icon_btn, btn_ghost, companion_sidebar_habitat, hairline_divider, chrome_nav_row,
    chrome_sub_row, paint_species_creature, studio_text_input, theme_toggle_pill, truncate_chars,
    CompanionHabitatEvent, NavIcon,
};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Vec2};
use focusdeck_core::companion::CompanionAction;
use focusdeck_core::git::remove_git_worktree;
use focusdeck_core::types::{
    InteractionMode, NotifyChannelConfig, OutboxItem, ProviderConfig, RealRoiSummary, Task,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn take_pending_ws_refresh(ctx: &egui::Context) -> bool {
    let flag = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::new("xyz_t4_pending_ws_refresh"), || {
            Arc::new(AtomicBool::new(false))
        })
        .clone()
    });
    flag.swap(false, Ordering::SeqCst)
}

fn ws_refresh_flag(ctx: &egui::Context) -> Arc<AtomicBool> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::new("xyz_t4_pending_ws_refresh"), || {
            Arc::new(AtomicBool::new(false))
        })
        .clone()
    })
}

impl FocusDeckApp {
    pub(super) fn render_app_rail(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        unread_l2: &[OutboxItem],
        active_workers: usize,
        providers: &[ProviderConfig],
    ) {        // ====================================================================
        // COLUMN 1: FAR-LEFT 44px XYZCODE APP RAIL (Icons Only)
        // ====================================================================
        egui::SidePanel::left("xyz_app_rail")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(44.0)
            .frame(
                Frame::NONE
                    .fill(p.shell)
                    .inner_margin(Margin::symmetric(6, 10)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    // Dual-Theme Adaptive Brand Logo (Light: V07 鼠尾草晴岚 / Dark: V10 翡翠深谷双芒)
                    let active_logo = if self.dark_mode {
                        self.logo_dark_tex.as_ref().or(self.logo_light_tex.as_ref())
                    } else {
                        self.logo_light_tex.as_ref().or(self.logo_dark_tex.as_ref())
                    };
                    if let Some(tex) = active_logo {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::splat(28.0))
                                .corner_radius(CornerRadius::same(7)),
                        )
                        .on_hover_text(if self.dark_mode {
                            "XyzCode · 翡翠深谷双芒徽标 (深色专属)"
                        } else {
                            "XyzCode · 鼠尾草晴岚徽标 (浅色专属)"
                        });
                    }
                    ui.add_space(12.0);

                    // 5 Crystal-Clear Top-Level Pillars (Zero Icon Clutter!)
                    if app_rail_icon_btn(ui, p, NavIcon::Layers, "对话工作台 (Ctrl+1)", self.tab == MainTab::Chat, None) {
                        self.tab = MainTab::Chat;
                    }
                    ui.add_space(6.0);
                    let in_tasks = matches!(self.tab, MainTab::Cockpit | MainTab::Workers | MainTab::Goldmines);
                    let task_dot = if !unread_l2.is_empty() {
                        Some(p.orange)
                    } else if active_workers > 0 {
                        Some(p.warning)
                    } else {
                        None
                    };
                    if app_rail_icon_btn(ui, p, NavIcon::Bell, "任务与拍板 · 预言机 / 后台池 / 体检 (Ctrl+2)", in_tasks, task_dot) {
                        if !in_tasks {
                            self.tab = MainTab::Cockpit;
                        }
                    }
                    ui.add_space(6.0);
                    let in_knowledge = matches!(self.tab, MainTab::Bank | MainTab::Workflows);
                    let habit_dot = if self.frame_cache.has_habits { Some(p.orange) } else { None };
                    if app_rail_icon_btn(ui, p, NavIcon::Brain, "知识与模板 · 上下文 / 记忆大脑 / 职业 (Ctrl+3)", in_knowledge, habit_dot) {
                        if !in_knowledge {
                            self.tab = MainTab::Bank;
                        }
                    }
                    ui.add_space(6.0);
                    let unread_ntf = self.frame_cache.unread_ntf;
                    let gh_act = self.frame_cache.gh_act;
                    let ntf_dot = if unread_ntf > 0 || gh_act > 0 { Some(p.orange) } else { None };
                    if app_rail_icon_btn(ui, p, NavIcon::Broadcast, "提醒与雷达 · 站内箱 / GitHub 防漏 / 14 渠道 (Ctrl+4)", self.tab == MainTab::Notify, ntf_dot) {
                        self.tab = MainTab::Notify;
                    }
                    ui.add_space(6.0);
                    let in_settings = matches!(self.tab, MainTab::Providers | MainTab::Plugins | MainTab::Gateway);
                    let set_dot = if providers.is_empty() {
                        Some(p.warning)
                    } else if self.orch.gateway_addr().is_some() {
                        Some(p.success)
                    } else {
                        None
                    };
                    if app_rail_icon_btn(ui, p, NavIcon::Sliders, "模型、插件与安全 · API / 插件市场 / MCP / 保险箱 (Ctrl+5)", in_settings, set_dot) {
                        if !in_settings {
                            self.tab = MainTab::Providers;
                        }
                    }
                });

                // Bottom Rail: Theme Toggle + Live Mini Digital Pet Avatar
                ui.with_layout(egui::Layout::bottom_up(Align::Center), |ui| {
                    let comp = self.frame_cache.comp_state.clone();
                    let sp = comp.current_species();
                    let (av, av_resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                    ui.painter().circle_filled(av.center(), 13.5, p.card_elevated);
                    let time_secs = ui.input(|i| i.time);
                    paint_species_creature(
                        ui.painter(),
                        av.center(),
                        10.0,
                        &sp,
                        comp.stage_progress(),
                        CompanionAction::Idle,
                        time_secs,
                        active_workers,
                        av_resp.hovered(),
                        false,
                        false,
                    );
                    let tip = if !comp.adopted {
                        "领养你的 XyzCode 专注数码蛋"
                    } else if comp.minimized {
                        "点击展开数码蛋侧栏栖息窝"
                    } else {
                        "点击打开数码蛋进化殿堂与图鉴"
                    };
                    if av_resp.on_hover_text(tip).clicked() {
                        if !comp.adopted {
                            self.show_companion_adopt = true;
                        } else if comp.minimized {
                            let mut next = comp;
                            next.minimized = false;
                            let _ = self.orch.save_companion_state(&next);
                        } else {
                            self.show_companion_hall = true;
                        }
                    }
                    ui.add_space(6.0);
                    if theme_toggle_pill(ui, p, self.dark_mode).clicked() {
                        self.toggle_theme(ctx);
                    }
                    ui.add_space(6.0);
                    let (lr, lresp) = ui.allocate_exact_size(Vec2::new(28.0, 22.0), Sense::click());
                    let lresp = lresp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{} · {}",
                            self.ui_lang.native_name(),
                            self.theme_preset.name(self.ui_lang)
                        ));
                    let active_l = self.show_appearance_popover;
                    ui.painter().rect_filled(
                        lr,
                        CornerRadius::same(7),
                        if active_l {
                            p.accent
                        } else if lresp.hovered() {
                            p.hover_bg
                        } else {
                            p.card_elevated
                        },
                    );
                    ui.painter().rect_stroke(
                        lr,
                        CornerRadius::same(7),
                        Stroke::new(1.0_f32, if active_l { p.accent } else { p.border }),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        lr.center(),
                        egui::Align2::CENTER_CENTER,
                        self.ui_lang.short_badge(),
                        egui::FontId::proportional(10.4),
                        if active_l { Color32::WHITE } else { p.fg_muted },
                    );
                    if lresp.clicked() {
                        self.show_appearance_popover = !self.show_appearance_popover;
                    }
                });
            });

        // ====================================================================
    }

    pub(super) fn render_sidebar(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        is_busy: bool,
        unread_l2: &[OutboxItem],
        active_workers: usize,
        tasks: &[Task],
        providers: &[ProviderConfig],
        channels: &[NotifyChannelConfig],
        roi: &RealRoiSummary,
    ) {
        // COLUMN 2: 234px XYZCODE WORKBENCH & WORKSPACES SIDEBAR
        // ====================================================================
        if self.sidebar_open {
            if take_pending_ws_refresh(ctx) {
                self.refresh_workspace_views();
            }
            egui::SidePanel::left("xyz_bots_sidebar")
                .resizable(false)
                .show_separator_line(false)
                .exact_width(234.0)
                .frame(
                    Frame::NONE
                        .fill(p.shell)
                        .inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 8 }),
                )
                .show(ctx, |ui| {
                    ui.set_max_width(214.0);
                    // Quiet, confident native wordmark (no flashy "ATELIER" tag)
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("XyzCode").color(p.fg).strong().size(14.5));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "+").on_hover_text("派发新任务 (Ctrl+K)").clicked() {
                                self.show_dispatch_modal = true;
                            }
                            if btn_ghost(ui, p, "‹").on_hover_text("收起侧栏").clicked() {
                                self.sidebar_open = false;
                                self.save_ui_prefs();
                            }
                        });
                    });
                    ui.add_space(6.0);

                    // XyzCode Rounded Search Box (SQLite FTS5 instant search!)
                    let search_resp = studio_text_input(
                        ui,
                        p,
                        &mut self.sidebar_search,
                        tr(self.ui_lang, "nav.search_hint"),
                        false,
                        f32::INFINITY,
                    );
                    if search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.sidebar_search.trim().is_empty() {
                        self.recall_query = self.sidebar_search.clone();
                        self.recall_hits = self.orch.store.search_recall(&self.recall_query, None, 1);
                        self.inspector_open = true;
                        self.inspector_tab = InspectorTab::Memory;
                        self.set_toast(format!("FTS5 原文回查命中 {} 条", self.recall_hits.len()));
                    }
                    ui.add_space(10.0);

                    // Scrollable Bots + Projects Body (reserving exact height for Companion Habitat + divider + bottom status bar)
                    let comp_state = self.frame_cache.comp_state.clone();
                    let show_habitat = comp_state.visible && !comp_state.minimized;
                    let has_squad_row = active_workers > 0
                        || comp_state.current_visitor_id.is_some()
                        || comp_state.pasture_roster.len() > 1;
                    let reserve_h = if show_habitat {
                        if comp_state.adopted {
                            if has_squad_row { 192.0 } else { 166.0 }
                        } else {
                            104.0
                        }
                    } else {
                        46.0
                    };
                    let list_h = (ui.available_height() - reserve_h).max(140.0);
                    egui::ScrollArea::vertical()
                        .id_salt("xyz_sidebar_scroll")
                        .auto_shrink([false, false])
                        .min_scrolled_height(list_h)
                        .max_height(list_h)
                        .show(ui, |ui| {
                            // --- SECTION 1: Workspace Pillars ---
                            let lang = self.ui_lang;
                            ui.label(RichText::new(tr(lang, "nav.workbench")).color(p.fg_subtle).strong().size(11.0));
                            ui.add_space(4.0);

                            let coord_sub = if is_busy {
                                "推理执行中..."
                            } else if active_workers > 0 {
                                "后台并发推进中"
                            } else {
                                "空闲待命"
                            };
                            let coord_dot = if is_busy || active_workers > 0 { Some(p.warning) } else { None };
                            let mode_meta = if self.orch.mode() == InteractionMode::Direct {
                                tr(lang, "comp.direct").trim_end_matches(" ▾")
                            } else {
                                tr(lang, "comp.steward").trim_end_matches(" ▾")
                            };
                            if chrome_nav_row(
                                ui,
                                p,
                                "FD",
                                p.warning_surface,
                                p.warning_fg,
                                tr(lang, "nav.chat"),
                                coord_sub,
                                mode_meta,
                                coord_dot,
                                self.tab == MainTab::Chat,
                            ) {
                                self.tab = MainTab::Chat;
                            }
                            ui.add_space(3.0);

                            // Pillar 2: Tasks, Decisions & Quality
                            let in_tasks = matches!(self.tab, MainTab::Cockpit | MainTab::Workers | MainTab::Goldmines);
                            let task_sub = if !unread_l2.is_empty() {
                                format!("{} 项待拍板 · {} 后台运行", unread_l2.len(), active_workers)
                            } else if active_workers > 0 {
                                format!("{} 个后台隔离任务运行中", active_workers)
                            } else {
                                "拍板预言机 · 任务池 · 体检".into()
                            };
                            let task_badge = if !unread_l2.is_empty() {
                                format!("{}待批", unread_l2.len())
                            } else if active_workers > 0 {
                                format!("{}运行", active_workers)
                            } else {
                                String::new()
                            };
                            if chrome_nav_row(
                                ui,
                                p,
                                "WK",
                                p.purple_surface,
                                p.purple_fg,
                                tr(lang, "nav.cockpit"),
                                &task_sub,
                                &task_badge,
                                if !unread_l2.is_empty() {
                                    Some(p.orange)
                                } else if active_workers > 0 {
                                    Some(p.warning)
                                } else {
                                    None
                                },
                                in_tasks,
                            ) {
                                if !in_tasks {
                                    self.tab = MainTab::Cockpit;
                                }
                            }
                            ui.add_space(3.0);

                            // Pillar 3: Knowledge, Memory Brain & Profession Templates
                            let in_knowledge = matches!(self.tab, MainTab::Bank | MainTab::Workflows);
                            let prof = self.orch.resolved_profession();
                            let bank_cnt = self.frame_cache.bank_cnt;
                            let know_sub = format!("{} · {} 条上下文资产", prof.name, bank_cnt);
                            if chrome_nav_row(
                                ui,
                                p,
                                "WF",
                                p.orange_surface,
                                p.orange_fg,
                                tr(lang, "nav.knowledge"),
                                &know_sub,
                                "",
                                None,
                                in_knowledge,
                            ) {
                                if !in_knowledge {
                                    self.tab = MainTab::Bank;
                                }
                            }
                            ui.add_space(3.0);

                            // Pillar 4: Notifications & GitHub Smart Radar
                            let unread_ntf = self.frame_cache.unread_ntf;
                            let gh_act = self.frame_cache.gh_act;
                            let ch_sub = if unread_ntf > 0 && gh_act > 0 {
                                format!("{} 未读 · GitHub {} 待处理", unread_ntf, gh_act)
                            } else if unread_ntf > 0 {
                                format!("{} 条未读通知", unread_ntf)
                            } else if gh_act > 0 {
                                format!("GitHub 防漏 {} 条待处理", gh_act)
                            } else {
                                "通知箱 · GitHub 防漏 · 14 渠道".into()
                            };
                            let ntf_badge = if unread_ntf > 0 {
                                format!("{}未读", unread_ntf)
                            } else if gh_act > 0 {
                                format!("GH {}", gh_act)
                            } else {
                                String::new()
                            };
                            if chrome_nav_row(
                                ui,
                                p,
                                "NT",
                                p.success_surface,
                                p.success_fg,
                                tr(lang, "nav.alerts"),
                                &ch_sub,
                                &ntf_badge,
                                if unread_ntf > 0 || gh_act > 0 { Some(p.orange) } else { None },
                                self.tab == MainTab::Notify,
                            ) {
                                self.tab = MainTab::Notify;
                            }
                            ui.add_space(3.0);

                            // Pillar 5: Models, Universal Plugin Marketplace & Security Gateway
                            let in_settings = matches!(self.tab, MainTab::Providers | MainTab::Plugins | MainTab::Gateway);
                            let gw_on = self.orch.gateway_addr().is_some();
                            let plg_n = self.frame_cache.plg_cnt;
                            let set_sub = if let Some(dp) = providers.iter().find(|x| x.is_default).or_else(|| providers.first()) {
                                if plg_n > 0 {
                                    format!("{} · {} 款插件", dp.name, plg_n)
                                } else if gw_on {
                                    format!("{} · MCP 已开启", dp.name)
                                } else {
                                    format!("{} · {}", dp.name, dp.default_model)
                                }
                            } else {
                                "模型 · 插件市场 · 安全".into()
                            };
                            if chrome_nav_row(
                                ui,
                                p,
                                "AI",
                                p.accent_surface,
                                p.accent_fg,
                                tr(lang, "nav.models"),
                                &set_sub,
                                if providers.is_empty() { tr(lang, "nav.setup") } else { "" },
                                if providers.is_empty() { Some(p.warning) } else if gw_on { Some(p.success) } else { None },
                                in_settings,
                            ) {
                                if !in_settings {
                                    self.tab = MainTab::Providers;
                                }
                            }

                            // Keep active running tasks surfaced gently if any exist
                            if !tasks.is_empty() {
                                ui.add_space(4.0);
                                for t in tasks.iter().take(2) {
                                    let st_zh = match t.status {
                                        focusdeck_core::types::TaskStatus::NeedsReview => "待拍板",
                                        focusdeck_core::types::TaskStatus::Running | focusdeck_core::types::TaskStatus::Verifying => "运行中",
                                        focusdeck_core::types::TaskStatus::Reworking => "返工中",
                                        focusdeck_core::types::TaskStatus::Queued => "排队中",
                                        focusdeck_core::types::TaskStatus::Done => "已完成",
                                        _ => "已中止",
                                    };
                                    let short_title = crate::widgets::truncate_chars(&t.title, 8);
                                    if chrome_sub_row(ui, p, NavIcon::List, &short_title, st_zh, self.tab == MainTab::Workers) {
                                        self.tab = MainTab::Workers;
                                    }
                                }
                            }
                            let _ = channels;

                            ui.add_space(10.0);
                            hairline_divider(ui, p);
                            ui.add_space(10.0);

                            // --- SECTION 2: Workspace Projects ---
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tr(lang, "nav.workspace")).color(p.fg_subtle).strong().size(11.0));
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if btn_ghost(ui, p, "+").on_hover_text("打开/切换本地工作区目录").clicked() {
                                        if let Some(dir) = rfd::FileDialog::new()
                                            .set_directory(self.orch.workspace_dir())
                                            .pick_folder()
                                        {
                                            let _ = self.orch.set_workspace_dir(&dir);
                                            self.reset_workspace_view_state();
                                            self.set_toast(format!("已切换工作区: {}", dir.display()));
                                        }
                                    }
                                    if btn_ghost(ui, p, "草稿")
                                        .on_hover_text("进入无项目临时草稿区（Scratch Mode，免选仓库即可开干，随时升格 Git 项目）")
                                        .clicked()
                                    {
                                        match self.orch.create_and_switch_scratch(None) {
                                            Ok(dir) => {
                                                self.reset_workspace_view_state();
                                                self.discovered_repos = self.orch.discover_multi_repos();
                                                self.set_toast(format!("已切入无项目草稿区：{}", dir.display()));
                                            }
                                            Err(e) => self.set_toast(e),
                                        }
                                    }
                                    if btn_ghost(ui, p, tr(lang, "nav.branch"))
                                        .on_hover_text("新建隔离 Git Worktree 分支（自动加载 xyzcode.json / t3.json Setup 脚本）")
                                        .clicked()
                                    {
                                        if self.wt_setup_cmd.trim().is_empty() {
                                            if let Some(cmd) = focusdeck_core::project_config::manifest_worktree_setup_command(&self.orch.workspace_dir()) {
                                                self.wt_setup_cmd = cmd;
                                            }
                                        }
                                        self.show_worktree_modal = true;
                                    }
                                });
                            });
                            ui.add_space(4.0);

                            let ws = self.orch.workspace_dir();
                            let proj_name = ws
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "workspace".into());
                            let branch = if self.diff_cache.1.is_empty() {
                                "main".to_string()
                            } else {
                                self.diff_cache.1.clone()
                            };

                            ui.horizontal(|ui| {
                                Frame::NONE
                                    .fill(p.accent_surface)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(4, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("WS").monospace().color(p.accent_fg).size(9.5).strong());
                                    });
                                ui.label(RichText::new(&proj_name).color(p.fg).strong().size(12.2))
                                    .on_hover_text(ws.to_string_lossy().to_string());
                                if self.orch.is_in_scratch_workspace() {
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        if btn_ghost(ui, p, "升格Git")
                                            .on_hover_text("一键 git init 将当前临时草稿区升格为正式 Git 项目")
                                            .clicked()
                                        {
                                            match self.orch.promote_scratch_workspace() {
                                                Ok(msg) => {
                                                    self.refresh_workspace_views_async(ctx);
                                                    self.set_toast(msg);
                                                }
                                                Err(e) => self.set_toast(e),
                                            }
                                        }
                                    });
                                }
                            });
                            if self.discovered_repos.len() > 1 {
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                                    for r in self.discovered_repos.clone().iter().take(4) {
                                        let lbl = if r.dirty_files > 0 {
                                            format!("{}*{}", truncate_chars(&r.name, 8), r.dirty_files)
                                        } else {
                                            truncate_chars(&r.name, 9)
                                        };
                                        if btn_ghost(ui, p, &lbl)
                                            .on_hover_text(format!("多仓切换：{} ({})", r.abs_path, r.branch))
                                            .clicked()
                                        {
                                            let _ = self.orch.set_workspace_dir(std::path::Path::new(&r.abs_path));
                                            self.reset_workspace_view_state();
                                            self.set_toast(format!("已切换子仓库：{}", r.name));
                                        }
                                    }
                                });
                            }
                            ui.add_space(5.0);

                            // Active Worktree + Live Worktree List (Multi-Worktree & Multi-Project Switcher)
                            let total_add: usize = self.diff_cache.2.iter().map(|f| f.additions).sum();
                            let total_del: usize = self.diff_cache.2.iter().map(|f| f.deletions).sum();
                            let cur_ws_str = ws.to_string_lossy().to_string();

                            if self.worktrees.is_empty() {
                                Frame::NONE
                                    .fill(p.card_selected)
                                    .corner_radius(CornerRadius::same(8))
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                                ui.painter().circle_filled(r.center(), 3.5, p.success);
                                                ui.label(RichText::new(branch).color(p.fg).strong().size(12.2));
                                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                    if total_add > 0 || total_del > 0 {
                                                        ui.label(RichText::new(format!("-{}", total_del)).monospace().color(p.danger_fg).size(10.5));
                                                        ui.label(RichText::new(format!("+{}", total_add)).monospace().color(p.success_fg).size(10.5));
                                                    } else {
                                                        ui.label(RichText::new("clean").color(p.fg_subtle).size(10.5));
                                                    }
                                                });
                                            });
                                            ui.add_space(3.0);
                                            ui.label(
                                                RichText::new(format!("{} files · Pure Rust Engine", self.diff_cache.2.len()))
                                                    .color(p.fg_subtle)
                                                    .size(10.8),
                                            );
                                        });
                                    });
                            } else {
                                let wts = self.worktrees.clone();
                                for wt in wts {
                                    let is_active_wt = wt.path.eq_ignore_ascii_case(&cur_ws_str)
                                        || (wt.is_primary && wt.branch == branch);
                                    let fill = if is_active_wt { p.card_selected } else { Color32::TRANSPARENT };
                                    let stroke = if is_active_wt {
                                        Stroke::new(1.0_f32, p.border)
                                    } else {
                                        Stroke::NONE
                                    };
                                    Frame::NONE
                                        .fill(fill)
                                        .corner_radius(CornerRadius::same(8))
                                        .stroke(stroke)
                                        .inner_margin(Margin::symmetric(9, 7))
                                        .show(ui, |ui| {
                                            ui.vertical(|ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                                    let dot_c = if is_active_wt { p.success } else { p.warning };
                                                    ui.painter().circle_filled(r.center(), 3.4, dot_c);
                                                    let lbl = truncate_chars(&wt.branch, 16);
                                                    if ui
                                                        .add(
                                                            egui::Label::new(
                                                                RichText::new(lbl)
                                                                    .color(if is_active_wt { p.fg } else { p.fg_muted })
                                                                    .strong()
                                                                    .size(12.0),
                                                            )
                                                            .sense(Sense::click()),
                                                        )
                                                        .on_hover_text(&wt.path)
                                                        .clicked()
                                                    {
                                                        let _ = self.orch.set_workspace_dir(std::path::Path::new(&wt.path));
                                                        self.reset_workspace_view_state();
                                                        self.set_toast(format!("已切换 Worktree: {}", wt.branch));
                                                    }
                                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                        if !wt.is_primary {
                                                            let now = ui.ctx().input(|i| i.time);
                                                            let confirm_id = egui::Id::new("xyz_confirm_rm_wt");
                                                            let armed = ui.ctx().data(|d| {
                                                                d.get_temp::<(String, f64)>(confirm_id)
                                                                    .map(|(p_arm, exp)| p_arm == wt.path && now < exp)
                                                                    .unwrap_or(false)
                                                            });
                                                            let rm_resp = if armed {
                                                                ui.add(
                                                                    egui::Button::new(
                                                                        RichText::new("删?").color(p.danger_fg).strong().size(10.2),
                                                                    )
                                                                    .fill(p.danger_surface)
                                                                    .stroke(Stroke::new(1.0_f32, p.danger))
                                                                    .corner_radius(CornerRadius::same(5)),
                                                                )
                                                                .on_hover_text("再次点击确认异步删除该隔离 Worktree")
                                                            } else {
                                                                btn_ghost(ui, p, "×").on_hover_text("清理隔离 Worktree（需二次确认）")
                                                            };
                                                            if rm_resp.clicked() {
                                                                if armed {
                                                                    ui.ctx().data_mut(|d| d.remove::<(String, f64)>(confirm_id));
                                                                    let ws_c = ws.clone();
                                                                    let wt_path_c = wt.path.clone();
                                                                    let toast = Arc::clone(&self.toast);
                                                                    let ref_flag = ws_refresh_flag(ctx);
                                                                    let ctx_c = ctx.clone();
                                                                    self.set_toast(format!("正在后台清理 Worktree「{}」…", wt.branch));
                                                                    self.rt.spawn(async move {
                                                                        let res = tokio::task::spawn_blocking(move || {
                                                                            remove_git_worktree(&ws_c, &wt_path_c)
                                                                        })
                                                                        .await
                                                                        .unwrap_or_else(|e| Err(format!("任务异常: {}", e)));
                                                                        if let Ok(mut t) = toast.lock() {
                                                                            *t = Some(match res {
                                                                                Ok(m) => m,
                                                                                Err(e) => e,
                                                                            });
                                                                        }
                                                                        ref_flag.store(true, Ordering::SeqCst);
                                                                        ctx_c.request_repaint();
                                                                    });
                                                                } else {
                                                                    ui.ctx().data_mut(|d| {
                                                                        d.insert_temp(confirm_id, (wt.path.clone(), now + 5.0));
                                                                    });
                                                                    self.set_toast(format!("再次点击「删?」确认清理 Worktree「{}」（5 秒内有效）", wt.branch));
                                                                }
                                                            }
                                                        } else if is_active_wt && (total_add > 0 || total_del > 0) {
                                                            ui.label(RichText::new(format!("-{}", total_del)).monospace().color(p.danger_fg).size(10.2));
                                                            ui.label(RichText::new(format!("+{}", total_add)).monospace().color(p.success_fg).size(10.2));
                                                        }
                                                    });
                                                });
                                                if is_active_wt {
                                                    ui.add_space(2.0);
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} · {} files",
                                                            if wt.is_primary { "primary" } else { "isolated fork" },
                                                            self.diff_cache.2.len()
                                                        ))
                                                        .color(p.fg_subtle)
                                                        .size(10.5),
                                                    );
                                                }
                                            });
                                        });
                                    ui.add_space(3.0);
                                }
                            }

                            // Recent projects quick switcher (if >1 project visited)
                            let recent_ws = self.orch.recent_workspaces();
                            if recent_ws.len() > 1 {
                                ui.add_space(6.0);
                                ui.label(RichText::new("RECENT").color(p.fg_subtle).size(9.8));
                                for rpath in recent_ws.into_iter().skip(1).take(3) {
                                    let bname = std::path::Path::new(&rpath)
                                        .file_name()
                                        .map(|s| s.to_string_lossy().to_string())
                                        .unwrap_or_else(|| rpath.clone());
                                    if chrome_sub_row(ui, p, NavIcon::Folder, &bname, "", false) {
                                        let _ = self.orch.set_workspace_dir(std::path::Path::new(&rpath));
                                        self.reset_workspace_view_state();
                                        self.set_toast(format!("已切换项目: {}", bname));
                                    }
                                }
                            }
                        });

                    // Bottom: Digital Egg Companion Habitat + Focus Timer Polling + XyzCode Used/ROI
                    if let Some(done_msg) = self.orch.poll_companion_focus_timer() {
                        self.set_toast(done_msg);
                    }
                    let tel = self.frame_cache.tel.clone();
                    let wl_ratio = self.frame_cache.wl_ratio;
                    let (comp_act, comp_bubble, comp_xp_pop, comp_heart, comp_flash, focus_rem) = self
                        .orch
                        .companion_rt
                        .lock()
                        .map(|mut rt| {
                            let _ = rt.maybe_attention_nudge(
                                &comp_state,
                                is_busy,
                                unread_l2.len(),
                                wl_ratio,
                            );
                            let now = std::time::Instant::now();
                            (
                                rt.current_action(is_busy),
                                rt.current_bubble().map(String::from),
                                rt.last_xp_pop.and_then(|(g, t)| if now < t { Some(g) } else { None }),
                                rt.heart_pop_until.map(|t| now < t).unwrap_or(false),
                                rt.evolve_flash_until.map(|t| now < t).unwrap_or(false),
                                rt.focus_remaining_secs(),
                            )
                        })
                        .unwrap_or((CompanionAction::Idle, None, None, false, false, None));

                    // Ordered top-down bottom container: Habitat Card -> Hairline Divider -> Status Row (zero overlap!)
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        if show_habitat {
                            ui.add_space(4.0);
                            match companion_sidebar_habitat(
                                ui,
                                p,
                                &comp_state,
                                comp_act,
                                comp_bubble.as_deref(),
                                comp_xp_pop,
                                comp_heart,
                                comp_flash,
                                active_workers,
                                focus_rem,
                            ) {
                                CompanionHabitatEvent::None => {}
                                CompanionHabitatEvent::PetClicked => {
                                    let _ = self.orch.pet_companion();
                                }
                                CompanionHabitatEvent::OpenHall => {
                                    self.show_companion_hall = true;
                                }
                                CompanionHabitatEvent::Minimize => {
                                    let mut next = comp_state.clone();
                                    next.minimized = true;
                                    let _ = self.orch.save_companion_state(&next);
                                    self.set_toast("数码蛋已缩至左下角小头像，点击可随时展开");
                                }
                                CompanionHabitatEvent::OpenAdopt => {
                                    self.show_companion_adopt = true;
                                }
                                CompanionHabitatEvent::HatchNow => {
                                    match self.orch.hatch_companion_egg(true) {
                                        Ok(sp) => {
                                            self.show_companion_hall = true;
                                            self.set_toast(format!("破壳孵化成功！诞生了 #{}「{}」", sp.id, sp.name));
                                        }
                                        Err(e) => self.set_toast(e),
                                    }
                                }
                                CompanionHabitatEvent::OpenChest => {
                                    match self.orch.open_companion_chest() {
                                        Ok(msg) => self.set_toast(msg),
                                        Err(e) => self.set_toast(e),
                                    }
                                }
                                CompanionHabitatEvent::ToggleFocusTimer => {
                                    if focus_rem.is_some() {
                                        self.orch.cancel_companion_focus_timer();
                                        self.set_toast("已结束宠物陪读专注钟");
                                    } else {
                                        self.orch.start_companion_focus_timer(25);
                                        self.set_toast("已开启 25 分钟宠物陪读专注钟（自动戴上耳机、静音杂讯）");
                                    }
                                }
                            }
                            ui.add_space(6.0);
                        }
                        hairline_divider(ui, p);
                        ui.add_space(4.0);
                        let w_sum = self.orch.wellness_summary();
                        ui.horizontal(|ui| {
                            let status_col = if is_busy { p.warning } else { p.success };
                            let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(dr.center(), 3.2, status_col);
                            let base_lbl = if is_busy {
                                "执行中".to_string()
                            } else if w_sum.continuous_mins > 0 {
                                format!(
                                    "就绪 · 专注 {}",
                                    focusdeck_core::wellness::format_duration_compact(w_sum.continuous_mins)
                                )
                            } else {
                                format!("就绪 · v{}", env!("CARGO_PKG_VERSION"))
                            };
                            let lbl_resp = ui
                                .add(
                                    egui::Label::new(RichText::new(base_lbl).color(p.fg_subtle).size(10.6))
                                        .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!(
                                    "连续专注 {} · 今日累计 {} · 今日休息 {} 次（点击打开作息守护）\n一次通过率 {}% · FS-Direct {}% · Attach {}ms",
                                    focusdeck_core::wellness::format_duration_zh(w_sum.continuous_mins),
                                    focusdeck_core::wellness::format_duration_zh(w_sum.today_mins),
                                    w_sum.breaks_taken_today,
                                    roi.first_pass_rate_pct,
                                    tel.fs_direct_ratio_pct,
                                    tel.avg_attach_ms
                                ));
                            if lbl_resp.clicked() {
                                self.tab = MainTab::Notify;
                                self.notify_show_github = false;
                                crate::widgets::set_collapsible_sections_open(
                                    ui.ctx(),
                                    &["xyz_ntf_wellness"],
                                    true,
                                );
                            }
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, p, "↻").on_hover_text("刷新工作区状态").clicked() {
                                    self.refresh_workspace_views();
                                }
                                let upd_tag = self
                                    .update_available
                                    .lock()
                                    .ok()
                                    .and_then(|g| g.clone())
                                    .filter(|c| c.has_update)
                                    .and_then(|c| {
                                        let skipped = self
                                            .orch
                                            .store
                                            .get_meta(focusdeck_core::updater::META_SKIPPED_UPDATE_TAG);
                                        if skipped.as_deref() == Some(c.latest_tag.as_str()) {
                                            None
                                        } else {
                                            Some(c.latest_tag)
                                        }
                                    });
                                if let Some(tag) = upd_tag {
                                    let b = ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("↑ {}", tag))
                                                    .color(p.success_fg)
                                                    .strong()
                                                    .size(10.0),
                                            )
                                            .fill(p.success_surface)
                                            .stroke(Stroke::new(1.0_f32, p.success.gamma_multiply(0.4)))
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("发现新版本，点击查看更新日志并一键校验升级");
                                    if b.clicked() {
                                        self.show_update_modal = true;
                                    }
                                } else if btn_ghost(ui, p, "↑")
                                    .on_hover_text(format!(
                                        "检查 XyzCode 更新（当前 v{} · /update）",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .clicked()
                                {
                                    self.show_update_modal = true;
                                    self.trigger_update_check_async(ctx, false);
                                }
                            });
                        });
                    });
                });
        }
    }
}
