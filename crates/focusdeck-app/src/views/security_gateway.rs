//! XyzCode Security, Capability 3-State, Encrypted Secrets Vault, Local API/MCP Gateway & Remote Pairing View.
//! Glacier Porcelain & Seafoam Mint modular design — balanced 2-column masonry, zero overlaps.

use crate::state::FocusDeckApp;
use crate::theme::Palette;
use crate::widgets::{
    btn_accent, btn_ghost, btn_primary, btn_secondary, collapsible_section, hairline_divider,
    middle_ellipsis, page_header, pill_badge, set_collapsible_sections_open, studio_text_input,
    Tone,
};
use eframe::egui::{self, Align, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};
use focusdeck_core::capabilities::PackMode;
use focusdeck_core::local_gateway::{
    create_scoped_api_token, generate_remote_pairing_code, list_api_tokens, list_paired_devices,
    revoke_api_token, revoke_paired_device, DEFAULT_GATEWAY_PORT,
};
use focusdeck_core::mcp_client::{ExternalMcpServer, McpTransport};
use std::collections::BTreeMap;
use std::sync::Arc;

impl FocusDeckApp {
    pub(super) fn render_security_gateway_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        p: &Palette,
    ) {
        let gw_addr = self.orch.gateway_addr();
        let vault_unlocked = self.orch.vault_is_unlocked();
        let tombstones = self.orch.list_memory_tombstones_14d();

        let sec_ids: &[&str] = &[
            "xyz_sec_mcp",
            "xyz_sec_packs",
            "xyz_sec_gateway",
            "xyz_sec_rules",
            "xyz_sec_vault",
            "xyz_sec_remote",
        ];
        page_header(
            ui,
            p,
            "安全 · 外部 MCP · 项目规则与网关",
            "出站 MCP Client · 仓库原生规则 · 三态能力包 · 加密保险箱 · 统一网关（按类折叠）",
            |ui| {
                if btn_ghost(ui, p, "全部收起").clicked() {
                    set_collapsible_sections_open(ui.ctx(), sec_ids, false);
                }
                if btn_ghost(ui, p, "全部展开").clicked() {
                    set_collapsible_sections_open(ui.ctx(), sec_ids, true);
                }
                pill_badge(
                    ui,
                    p,
                    &format!("防复活锁 {}", tombstones.len()),
                    Tone::Neutral,
                );
                pill_badge(
                    ui,
                    p,
                    if vault_unlocked { "保险箱已解锁" } else { "保险箱锁定" },
                    if vault_unlocked { Tone::Success } else { Tone::Warning },
                );
                pill_badge(
                    ui,
                    p,
                    if gw_addr.is_some() { "网关运行中" } else { "网关默认关" },
                    if gw_addr.is_some() { Tone::Brand } else { Tone::Neutral },
                );
            },
        );

        egui::ScrollArea::vertical()
            .id_salt("xyzcode_security_gateway_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let col_w = ((ui.available_width() - 16.0) * 0.5).max(220.0);
                // Unified Single 2-Column Masonry: guarantees exact 50/50 alignment & zero right-edge drift!
                ui.columns(2, |cols| {
                    cols[0].set_max_width(col_w);
                    cols[1].set_max_width(col_w);

                    // ================================================================
                    // LEFT COLUMN: Outbound MCP Client (Open) -> Capability Packs (Folded) -> Local Gateway (Folded)
                    // ================================================================
                    let mcp_list = self.orch.list_external_mcp_servers();
                    collapsible_section(
                        &mut cols[0],
                        p,
                        sec_ids[0],
                        "一、外部 MCP Client 连接器",
                        &format!("已连 {} 服", mcp_list.len()),
                        Tone::Brand,
                        true,
                        |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("纯 Rust 出站直连外部 MCP，默认清单 1 行索引省 95% Token")
                                    .color(p.fg_muted)
                                    .size(11.0),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, p, if self.show_mcp_import { "收起导入" } else { "导入 mcp.json" }).clicked() {
                                    self.show_mcp_import = !self.show_mcp_import;
                                }
                            });
                        });
                        ui.add_space(6.0);

                        if self.show_mcp_import {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.mcp_import_json)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("粘贴标准 {\"mcpServers\": {...}} JSON..."),
                            );
                            ui.add_space(4.0);
                            if btn_primary(ui, p, "一键导入全部 MCP Server").clicked() {
                                let raw = std::mem::take(&mut self.mcp_import_json);
                                match self.orch.import_external_mcp_json(&raw) {
                                    Ok(added) => {
                                        self.show_mcp_import = false;
                                        self.set_toast(format!("成功导入 {} 个外部 MCP Server（已默认设为清单省 Token）", added.len()));
                                    }
                                    Err(e) => self.set_toast(e),
                                }
                            }
                            ui.add_space(6.0);
                            hairline_divider(ui, p);
                            ui.add_space(6.0);
                        }

                        // Quick Add Single MCP Server Form (clean 2-row layout — exact symmetry with right card!)
                        ui.horizontal(|ui| {
                            studio_text_input(ui, p, &mut self.mcp_new_name, "名称 (如 context7)", false, (ui.available_width() - 158.0).max(80.0));
                            if (if self.mcp_new_is_http { btn_accent(ui, p, "HTTP") } else { btn_ghost(ui, p, "HTTP") }).clicked() {
                                self.mcp_new_is_http = true;
                            }
                            if (if !self.mcp_new_is_http { btn_accent(ui, p, "Stdio") } else { btn_ghost(ui, p, "Stdio") }).clicked() {
                                self.mcp_new_is_http = false;
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let ep_hint = if self.mcp_new_is_http { "Streamable HTTP URL (https://.../mcp)" } else { "命令 (如 npx)" };
                            studio_text_input(ui, p, &mut self.mcp_new_endpoint, ep_hint, false, (ui.available_width() - 92.0).max(90.0));
                            if btn_primary(ui, p, "添加").clicked()
                                && !self.mcp_new_name.trim().is_empty()
                                && !self.mcp_new_endpoint.trim().is_empty()
                            {
                                let args: Vec<String> = self
                                    .mcp_new_args
                                    .split_whitespace()
                                    .map(String::from)
                                    .collect();
                                let srv = ExternalMcpServer {
                                    id: String::new(),
                                    name: self.mcp_new_name.trim().to_string(),
                                    transport: if self.mcp_new_is_http {
                                        McpTransport::StreamableHttp
                                    } else {
                                        McpTransport::Stdio
                                    },
                                    command: if self.mcp_new_is_http { String::new() } else { self.mcp_new_endpoint.trim().to_string() },
                                    args,
                                    url: if self.mcp_new_is_http { self.mcp_new_endpoint.trim().to_string() } else { String::new() },
                                    env_or_headers: BTreeMap::new(),
                                    mode: PackMode::Manifest,
                                    cached_tools: vec![],
                                    last_status: "已添加 (点击探测工具)".into(),
                                    last_synced_at: None,
                                };
                                match self.orch.upsert_external_mcp_server(srv) {
                                    Ok(s) => {
                                        self.mcp_new_name.clear();
                                        self.mcp_new_endpoint.clear();
                                        self.mcp_new_args.clear();
                                        self.set_toast(format!("已添加外部 MCP「{}」", s.name));
                                    }
                                    Err(e) => self.set_toast(format!("添加失败: {}", e)),
                                }
                            }
                        });
                        if !self.mcp_new_is_http {
                            ui.add_space(4.0);
                            studio_text_input(ui, p, &mut self.mcp_new_args, "Stdio 启动参数（空格分隔，如 -y @upstash/context7-mcp）", false, f32::INFINITY);
                        }

                        ui.add_space(6.0);
                        if mcp_list.is_empty() {
                            ui.label(RichText::new("暂无外部 MCP Server；可直接粘贴标准 mcp.json 一键导入。").color(p.fg_subtle).size(11.0));
                        } else {
                            for srv in mcp_list {
                                Frame::NONE
                                    .fill(p.card_elevated)
                                    .corner_radius(CornerRadius::same(8))
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .inner_margin(Margin::symmetric(9, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                            ui.label(RichText::new(&srv.name).color(p.fg).strong().size(11.6));
                                            pill_badge(ui, p, srv.transport.label(), Tone::Neutral);
                                            pill_badge(ui, p, &format!("{} 工具", srv.cached_tools.len()), Tone::Success);
                                        });
                                        ui.add_space(3.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                                            for mode in [PackMode::AlwaysOn, PackMode::Manifest, PackMode::Off] {
                                                let act = srv.mode == mode;
                                                if (if act { btn_accent(ui, p, mode.label_zh()) } else { btn_ghost(ui, p, mode.label_zh()) }).clicked() {
                                                    let _ = self.orch.set_external_mcp_mode(&srv.id, mode);
                                                }
                                            }
                                            if btn_ghost(ui, p, "探测").clicked() {
                                                let sid = srv.id.clone();
                                                let sname = srv.name.clone();
                                                self.spawn_bg_io(
                                                    ctx,
                                                    Some(format!("正在后台探测 MCP「{}」...", sname)),
                                                    false,
                                                    move |orch| {
                                                        Some(match orch.probe_external_mcp(&sid) {
                                                            Ok(u) => format!("MCP「{}」{}", u.name, u.last_status),
                                                            Err(e) => format!("探测失败: {}", e),
                                                        })
                                                    },
                                                );
                                            }
                                            if btn_ghost(ui, p, "×").on_hover_text("移除此外部 MCP Server").clicked() {
                                                let _ = self.orch.remove_external_mcp_server(&srv.id);
                                            }
                                        });
                                        let safe_ep = if srv.transport == McpTransport::StreamableHttp {
                                            format!("{} · {}", srv.safe_display_url(), srv.last_status)
                                        } else {
                                            srv.last_status.clone()
                                        };
                                        ui.label(RichText::new(safe_ep).color(p.fg_subtle).size(10.4));
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    });

                    cols[0].add_space(10.0);

                    collapsible_section(
                        &mut cols[0],
                        p,
                        sec_ids[1],
                        "二、能力包三态按需加载",
                        "清单 1 行",
                        Tone::Brand,
                        false,
                        |ui| {
                        ui.label(
                            RichText::new("将低频工具设为「清单」可节省约 60% 系统提示词 Token，需要时由 AI 自动 use_pack 挂载。")
                                .color(p.fg_muted)
                                .size(11.0),
                        );
                        ui.add_space(8.0);

                        let packs = self.orch.list_capability_packs();
                        for pk in packs {
                            Frame::NONE
                                .fill(p.card_elevated)
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .inner_margin(Margin::symmetric(9, 6))
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&pk.def.title).color(p.fg).strong().size(11.8));
                                            if pk.mounted_in_session {
                                                pill_badge(ui, p, "已挂载", Tone::Success);
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                for mode in [PackMode::Off, PackMode::Manifest, PackMode::AlwaysOn] {
                                                    let active = pk.mode == mode;
                                                    let r = if active {
                                                        btn_accent(ui, p, mode.label_zh())
                                                    } else {
                                                        btn_ghost(ui, p, mode.label_zh())
                                                    };
                                                    if r.clicked() {
                                                        let _ = self.orch.set_capability_pack_mode(&pk.def.id, mode);
                                                        self.set_toast(format!("「{}」已设为 {}", pk.def.title, mode.label_zh()));
                                                    }
                                                }
                                            });
                                        });
                                        ui.label(
                                            RichText::new(&pk.def.one_line_summary)
                                                .color(p.fg_subtle)
                                                .size(10.5),
                                        );
                                    });
                                });
                            ui.add_space(5.0);
                        }
                    });

                    cols[0].add_space(10.0);

                    let gw_badge = gw_addr.clone().unwrap_or_else(|| "默认关".into());
                    collapsible_section(
                        &mut cols[0],
                        p,
                        sec_ids[2],
                        "三、本地统一 API & MCP 网关",
                        &gw_badge,
                        if gw_addr.is_some() { Tone::Success } else { Tone::Neutral },
                        gw_addr.is_some(),
                        |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            if gw_addr.is_none() {
                                ui.checkbox(&mut self.gw_bind_lan, "允许局域网手机访问 (0.0.0.0)")
                                    .on_hover_text("默认仅本机 127.0.0.1；勾选后手机可通过同 Wi-Fi / Tailscale 打开 /mobile 拍板台");
                            } else {
                                ui.label(RichText::new("网关监听中 · /v1/* · /mcp · /mobile").color(p.fg_muted).size(11.2));
                            }
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if let Some(ref addr) = gw_addr {
                                    if btn_secondary(ui, p, "停止").clicked() {
                                        self.orch.stop_gateway();
                                        self.set_toast("本地 API & MCP 网关已停止");
                                    }
                                    pill_badge(ui, p, addr, Tone::Success);
                                } else if btn_primary(ui, p, "启动网关").clicked() {
                                    let orch = Arc::clone(&self.orch);
                                    let toast = Arc::clone(&self.toast);
                                    let ctx_c = ctx.clone();
                                    let bind_addr = if self.gw_bind_lan {
                                        Some(format!("0.0.0.0:{}", DEFAULT_GATEWAY_PORT))
                                    } else {
                                        None
                                    };
                                    self.rt.spawn(async move {
                                        match orch.start_gateway(bind_addr.as_deref()).await {
                                            Ok(a) => {
                                                if let Ok(mut t) = toast.lock() {
                                                    *t = Some(format!("网关已监听 http://{} (Origin CSRF 拦截已启用)", a));
                                                }
                                            }
                                            Err(e) => {
                                                if let Ok(mut t) = toast.lock() {
                                                    *t = Some(format!("启动网关失败: {}", e));
                                                }
                                            }
                                        }
                                        ctx_c.request_repaint();
                                    });
                                }
                            });
                        });
                        ui.label(
                            RichText::new("默认监听 127.0.0.1:17830，提供 /v1/*、/mcp (JSON-RPC 2.0) 与 /compat/openai/v1/*；强制拒绝 Origin 跨站头，令牌仅存 SHA-256 哈希。")
                                .color(p.fg_muted)
                                .size(11.0),
                        );
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            studio_text_input(ui, p, &mut self.gw_token_label, "令牌备注 (MCP 客户端)", false, (ui.available_width() - 176.0).max(76.0));
                            if btn_accent(ui, p, "+ 令牌").clicked() {
                                let label = std::mem::take(&mut self.gw_token_label);
                                let scopes = vec![
                                    "read".into(),
                                    "chat".into(),
                                    "bank".into(),
                                    "oracle".into(),
                                    "approval".into(),
                                    "memory_write".into(),
                                ];
                                match create_scoped_api_token(&self.orch.state_dir, &label, scopes) {
                                    Ok(created) => {
                                        self.gw_last_created_token = Some(created.plaintext_token);
                                        self.set_toast("已生成新令牌（明文仅展示一次，请立即复制）");
                                    }
                                    Err(e) => self.set_toast(format!("生成令牌失败: {}", e)),
                                }
                            }
                            if btn_ghost(ui, p, "复制 MCP").clicked() {
                                let port = gw_addr
                                    .as_deref()
                                    .and_then(|s| s.rsplit(':').next())
                                    .unwrap_or("17830");
                                let snippet = format!(
                                    "{{\"mcpServers\":{{\"xyzcode\":{{\"url\":\"http://127.0.0.1:{}/mcp\",\"headers\":{{\"Authorization\":\"Bearer <YOUR_XYZ_TOKEN>\"}}}}}}}}",
                                    port
                                );
                                ctx.copy_text(snippet);
                                self.set_toast("已复制 Streamable HTTP MCP JSON 配置");
                            }
                        });

                        if let Some(ref raw_tok) = self.gw_last_created_token.clone() {
                            ui.add_space(6.0);
                            Frame::NONE
                                .fill(p.accent_surface)
                                .corner_radius(CornerRadius::same(7))
                                .stroke(Stroke::new(1.0_f32, p.accent))
                                .inner_margin(Margin::symmetric(9, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(middle_ellipsis(raw_tok, 24)).monospace().color(p.accent_fg).strong().size(11.0));
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if btn_ghost(ui, p, "×").clicked() {
                                                self.gw_last_created_token = None;
                                            }
                                            if btn_primary(ui, p, "复制明文").clicked() {
                                                ctx.copy_text(raw_tok.clone());
                                                self.set_toast("已复制 Bearer Token 到剪贴板");
                                            }
                                        });
                                    });
                                });
                        }

                        let tokens = list_api_tokens(&self.orch.state_dir);
                        if !tokens.is_empty() {
                            ui.add_space(6.0);
                            for t in tokens.iter().take(4) {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&t.label).color(p.fg).strong().size(11.4));
                                    ui.label(RichText::new(&t.token_prefix).monospace().color(p.fg_subtle).size(10.6));
                                    pill_badge(
                                        ui,
                                        p,
                                        if t.revoked { "已吊销" } else { "有效" },
                                        if t.revoked { Tone::Danger } else { Tone::Success },
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        if !t.revoked && btn_ghost(ui, p, "吊销").clicked() {
                                            let _ = revoke_api_token(&self.orch.state_dir, &t.id);
                                            self.set_toast(format!("已即时吊销令牌「{}」", t.label));
                                        }
                                    });
                                });
                            }
                        }
                    });

                    // ================================================================
                    // RIGHT COLUMN: Project Rules (Open) -> Encrypted Vault (Folded) -> Remote Pairing (Folded)
                    // ================================================================
                    let rep = self.rules_report.clone();
                    collapsible_section(
                        &mut cols[1],
                        p,
                        sec_ids[3],
                        "四、仓库原生规则引擎",
                        &format!("~{} tok", rep.estimated_tokens),
                        if rep.over_budget { Tone::Danger } else { Tone::Success },
                        true,
                        |ui| {
                        let port_alloc = self.orch.current_worktree_port_allocation();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("自动识别 AGENTS.md / .xyzcode/rules/*.md，按 Glob 触发")
                                    .color(p.fg_muted)
                                    .size(11.0),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, p, "↻ 重扫").clicked() {
                                    self.rules_report = self.orch.evaluate_workspace_rules(&[]);
                                    self.set_toast(format!("已扫描仓库规则：命中 {} / {}", self.rules_report.active_count, self.rules_report.discovered.len()));
                                }
                                if btn_ghost(ui, p, "消融体检 →")
                                    .on_hover_text("打开规则消融实验室：删减无效旧规则，将漏防红线升级为硬 Hook")
                                    .clicked()
                                {
                                    self.tab = crate::state::MainTab::Bank;
                                    self.bank_show_lenses = true;
                                    self.bank_show_epistemic = false;
                                    set_collapsible_sections_open(ui.ctx(), &["xyz_lens_ablation_lab"], true);
                                }
                            });
                        });
                        ui.add_space(6.0);

                        if rep.discovered.is_empty() {
                            ui.label(RichText::new("当前仓库尚未检测到项目规则文件，可在下方一键创建 .xyzcode/rules/*.md。").color(p.fg_subtle).size(11.0));
                        } else {
                            for rule in rep.discovered.iter().take(6) {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                    pill_badge(
                                        ui,
                                        p,
                                        if rule.active { "已激活" } else { "待命中" },
                                        if rule.active { Tone::Success } else { Tone::Neutral },
                                    );
                                    ui.label(RichText::new(&rule.rel_path).monospace().color(p.fg).strong().size(11.0));
                                    ui.label(
                                        RichText::new(format!("({} · {} 字)", rule.trigger.label(), rule.char_count))
                                            .color(p.fg_subtle)
                                            .size(10.4),
                                    );
                                });
                            }
                        }

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            studio_text_input(ui, p, &mut self.rule_new_name, "规则名 (rust-api)", false, 118.0);
                            studio_text_input(ui, p, &mut self.rule_new_globs, "Glob (src/**, *.rs)", false, (ui.available_width() - 8.0).max(90.0));
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            studio_text_input(ui, p, &mut self.rule_new_body, "规则正文内容（留空使用工程模板）", false, (ui.available_width() - 120.0).max(90.0));
                            if btn_accent(ui, p, "+ 新建规则").clicked() && !self.rule_new_name.trim().is_empty() {
                                let globs: Vec<String> = self
                                    .rule_new_globs
                                    .split(',')
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                let body = if self.rule_new_body.trim().is_empty() {
                                    "遵循模块单一职责、错误必须显式处理、不得修改既有测试。".to_string()
                                } else {
                                    std::mem::take(&mut self.rule_new_body)
                                };
                                match self.orch.create_workspace_rule(&self.rule_new_name, &self.rule_new_name, &globs, &body) {
                                    Ok(path) => {
                                        self.rule_new_name.clear();
                                        self.rule_new_globs.clear();
                                        self.rules_report = self.orch.evaluate_workspace_rules(&[]);
                                        self.set_toast(format!("已创建项目规则 {}", path));
                                    }
                                    Err(e) => self.set_toast(e),
                                }
                            }
                        });

                        ui.add_space(8.0);
                        hairline_divider(ui, p);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(RichText::new("Worktree 端口防撞车").color(p.fg).strong().size(11.6));
                            pill_badge(ui, p, &format!("PORT {} · VITE {}", port_alloc.port, port_alloc.vite_port), Tone::Brand);
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_secondary(ui, p, "生成 .worktreeinclude").clicked() {
                                    match self.orch.ensure_worktreeinclude() {
                                        Ok(m) => self.set_toast(m),
                                        Err(e) => self.set_toast(e),
                                    }
                                }
                            });
                        });
                    });

                    cols[1].add_space(10.0);

                    // Encrypted Secrets Vault (Folded by default)
                    collapsible_section(
                        &mut cols[1],
                        p,
                        sec_ids[4],
                        "五、加密秘密保险箱与隐私护栏",
                        if vault_unlocked { "已解锁" } else { "$XYZ_SECRET_*" },
                        if vault_unlocked { Tone::Success } else { Tone::Neutral },
                        false,
                        |ui| {
                        ui.label(
                            RichText::new("PBKDF2-HMAC-SHA256 + Encrypt-then-MAC 落盘加密；Shell 仅静态注入命令中显式引用的密钥，绝不泄露给模型或日志。")
                                .color(p.fg_muted)
                                .size(11.0),
                        );
                        ui.add_space(8.0);

                        if !vault_unlocked {
                            let exists = self.orch.vault_exists();
                            ui.horizontal(|ui| {
                                studio_text_input(
                                    ui,
                                    p,
                                    &mut self.vault_passphrase,
                                    if exists { "输入主口令解锁保险箱..." } else { "设置主口令创建加密保险箱 (≥4字符)..." },
                                    true,
                                    (ui.available_width() - 112.0).max(90.0),
                                );
                                if btn_primary(ui, p, if exists { "解锁" } else { "创建解锁" }).clicked() {
                                    let pass = std::mem::take(&mut self.vault_passphrase);
                                    match self.orch.vault_unlock(&pass) {
                                        Ok(n) => self.set_toast(format!("秘密保险箱已解锁（当前存有 {} 条密钥）", n)),
                                        Err(e) => self.set_toast(format!("解锁失败: {}", e)),
                                    }
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("保险箱已解锁（锁定时自动清零内存）").color(p.success_fg).size(11.4));
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if btn_secondary(ui, p, "立即锁定").clicked() {
                                        self.orch.vault_lock();
                                        self.set_toast("秘密保险箱已锁定并清零内存密钥");
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                studio_text_input(ui, p, &mut self.vault_new_name, "名称 (DEPLOY_TOKEN)", false, 118.0);
                                studio_text_input(ui, p, &mut self.vault_new_value, "秘密值", true, (ui.available_width() - 78.0).max(70.0));
                                if btn_accent(ui, p, "存入").clicked() {
                                    let n = self.vault_new_name.clone();
                                    let v = std::mem::take(&mut self.vault_new_value);
                                    match self.orch.vault_set_secret(&n, &v, "") {
                                        Ok(meta) => {
                                            self.vault_new_name.clear();
                                            self.set_toast(format!("已加密存入 $XYZ_SECRET_{}", meta.name));
                                        }
                                        Err(e) => self.set_toast(format!("存入失败: {}", e)),
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            let metas = self.orch.vault_list_meta();
                            if metas.is_empty() {
                                ui.label(RichText::new("尚未存入密钥；在 Shell 命令写 $XYZ_SECRET_<NAME> 即可按需注入。").color(p.fg_subtle).size(11.0));
                            } else {
                                for m in metas {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(format!("$XYZ_SECRET_{}", m.name)).monospace().color(p.fg).strong().size(11.2));
                                        ui.label(RichText::new(&m.masked_preview).monospace().color(p.fg_subtle).size(10.8));
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if btn_ghost(ui, p, "删除").clicked() {
                                                let _ = self.orch.vault_delete_secret(&m.name);
                                                self.set_toast(format!("已删除 $XYZ_SECRET_{}", m.name));
                                            }
                                        });
                                    });
                                }
                            }
                        }

                        ui.add_space(8.0);
                        hairline_divider(ui, p);
                        ui.add_space(6.0);
                        let paused = self.orch.is_desktop_takeover_paused();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("桌面接管总闸 & 敏感应用硬屏蔽").color(p.fg).strong().size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                let lbl = if paused { "恢复桌面控制" } else { "暂停桌面接管" };
                                if (if paused { btn_accent(ui, p, lbl) } else { btn_secondary(ui, p, lbl) }).clicked() {
                                    self.orch.set_desktop_takeover_paused(!paused);
                                    self.set_toast(if !paused {
                                        "已全局暂停 AI 桌面键鼠与截屏接管"
                                    } else {
                                        "已恢复受保护桌面交互（密码库/安全中心仍硬屏蔽）"
                                    });
                                }
                            });
                        });
                        ui.label(
                            RichText::new("存储隐私护栏常驻：AI 文件/Shell 硬拦截 secrets.vault、api-tokens.json 与本地核心数据库。")
                                .color(p.fg_subtle)
                                .size(10.6),
                        );
                    });

                    cols[1].add_space(10.0);

                    collapsible_section(
                        &mut cols[1],
                        p,
                        sec_ids[5],
                        "六、远端加密配对审批桥",
                        "HMAC 签名",
                        Tone::Brand,
                        false,
                        |ui| {
                        ui.label(
                            RichText::new("通过 6 位一次性配对码绑定手机/副机，实现离桌审批 L2 交付卡、查看状态与轻抚桌宠。")
                                .color(p.fg_muted)
                                .size(11.2),
                        );
                        ui.add_space(8.0);

                        let (ticket, devices) = list_paired_devices(&self.orch.state_dir);
                        ui.horizontal(|ui| {
                            if btn_primary(ui, p, "生成 6 位配对码 (5 分钟有效)").clicked() {
                                match generate_remote_pairing_code(&self.orch.state_dir) {
                                    Ok(tk) => self.set_toast(format!("已生成一次性配对码：{}", tk.code)),
                                    Err(e) => self.set_toast(format!("生成失败: {}", e)),
                                }
                            }
                            if let Some(ref tk) = ticket {
                                Frame::NONE
                                    .fill(p.accent_surface)
                                    .corner_radius(CornerRadius::same(8))
                                    .stroke(Stroke::new(1.2_f32, p.accent))
                                    .inner_margin(Margin::symmetric(12, 4))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(&tk.code).monospace().color(p.accent_fg).strong().size(15.5));
                                    });
                            }
                        });

                        ui.add_space(6.0);
                        let pair_port = gw_addr
                            .as_deref()
                            .and_then(|s| s.rsplit(':').next())
                            .map(String::from)
                            .unwrap_or_else(|| DEFAULT_GATEWAY_PORT.to_string());
                        let lan_host = focusdeck_core::local_gateway::detect_lan_ipv4()
                            .unwrap_or_else(|| "127.0.0.1".into());
                        let mobile_url = if let Some(ref tk) = ticket {
                            format!("http://{}:{}/mobile?code={}", lan_host, pair_port, tk.code)
                        } else {
                            format!("http://{}:{}/mobile", lan_host, pair_port)
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            ui.label(
                                RichText::new(format!("📱 手机拍板 PWA：{}", mobile_url))
                                    .monospace()
                                    .color(p.accent_fg)
                                    .size(10.6),
                            );
                            if btn_secondary(ui, p, "复制手机链接").clicked() {
                                ctx.copy_text(mobile_url.clone());
                                self.set_toast(format!("已复制手机远程拍板 PWA 链接：{}", mobile_url));
                            }
                        });
                        if gw_addr.as_deref().map(|a| a.starts_with("127.0.0.1")).unwrap_or(true) {
                            ui.label(
                                RichText::new("提示：在左侧「三、本地网关」勾选「允许局域网手机访问 (0.0.0.0)」并启动后，同 Wi-Fi 手机即可直接打开。")
                                    .color(p.fg_subtle)
                                    .size(10.2),
                            );
                        }
                        ui.add_space(6.0);
                        hairline_divider(ui, p);
                        ui.add_space(6.0);

                        // Git Push Hook Anti-Poisoning Audit + Worktree Maintenance + Scheduled Catch-Up
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            if btn_secondary(ui, p, "🔍 体检 Git Push Hook").clicked() {
                                let risks = self.orch.audit_git_push_hooks();
                                if risks.is_empty() {
                                    self.set_toast("✓ Git Push Hook 体检安全：未发现可疑本地钩子脚本");
                                } else {
                                    let names: Vec<String> = risks.iter().map(|r| r.hook_name.clone()).collect();
                                    self.set_toast(format!("⚠ 发现 {} 处本地 Git Hook：{}（推送前请人工复核）", risks.len(), names.join("、")));
                                }
                            }
                            if btn_secondary(ui, p, "🧹 清理过期 Worktree (7天)").clicked() {
                                let rep = self.orch.cleanup_stale_worktrees(7);
                                self.set_toast(format!(
                                    "Worktree 清理完成：扫描 {} · 移除 {} · 受保护 {}",
                                    rep.scanned,
                                    rep.removed.len(),
                                    rep.protected.len()
                                ));
                            }
                            let mut auto_pull = self.orch.auto_pull_before_worktree_enabled();
                            if ui
                                .checkbox(&mut auto_pull, "开分支前自动 git pull --ff-only")
                                .on_hover_text("主干干净时自动快进拉取最新代码再建隔离 Worktree")
                                .changed()
                            {
                                let _ = self.orch.set_auto_pull_before_worktree(auto_pull);
                            }
                        });
                        if let Some(mf) = self.orch.project_manifest() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "已自动加载仓库清单：{}（{} 条生命周期脚本）",
                                    mf.source_file.as_deref().unwrap_or("xyzcode.json"),
                                    mf.scripts.len()
                                ))
                                .color(p.success_fg)
                                .size(10.6),
                            );
                        }
                        ui.add_space(6.0);
                        hairline_divider(ui, p);
                        ui.add_space(6.0);

                        // Scheduled Catch-Up Pet Tasks (Survives sleep/restart!)
                        let scheds = self.orch.scheduled_pet_tasks();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("🐾 宠物定时巡检任务（含休眠后自动补跑 · {} 条）", scheds.len()))
                                    .color(p.fg)
                                    .strong()
                                    .size(11.4),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_ghost(ui, p, "+ 添加定时早报").clicked() {
                                    let task = focusdeck_core::t3_powerpack::ScheduledPetTask {
                                        id: format!("sched_{}", chrono::Utc::now().timestamp_millis()),
                                        title: if self.sched_title.trim().is_empty() {
                                            "宠物进度巡检".into()
                                        } else {
                                            self.sched_title.trim().to_string()
                                        },
                                        action: focusdeck_core::t3_powerpack::ScheduledTaskAction::PetProgressBrief,
                                        prompt: String::new(),
                                        interval_mins: self.sched_interval_mins.max(15),
                                        enabled: true,
                                        next_run_at: (chrono::Utc::now() + chrono::Duration::minutes(self.sched_interval_mins.max(15) as i64)).to_rfc3339(),
                                        last_run_at: None,
                                        run_count: 0,
                                    };
                                    if self.orch.save_scheduled_pet_task(task).is_ok() {
                                        self.set_toast("已创建宠物定时巡检任务（关机错过会在开机时自动补跑）");
                                    }
                                }
                            });
                        });
                        for st in scheds.iter().take(3) {
                            ui.horizontal(|ui| {
                                pill_badge(ui, p, st.action.label(), Tone::Neutral);
                                ui.label(RichText::new(&st.title).color(p.fg_muted).size(10.8));
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if btn_ghost(ui, p, "×").clicked() {
                                        let _ = self.orch.remove_scheduled_pet_task(&st.id);
                                    }
                                });
                            });
                        }
                        ui.add_space(6.0);
                        hairline_divider(ui, p);
                        ui.add_space(6.0);

                        if devices.is_empty() {
                            ui.label(RichText::new("暂无已配对远端设备。启动本地网关后即可配对。").color(p.fg_subtle).size(11.2));
                        } else {
                            for dev in devices.iter().take(5) {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&dev.device_name).color(p.fg).strong().size(11.4));
                                    ui.label(RichText::new(&dev.device_id).monospace().color(p.fg_subtle).size(10.4));
                                    pill_badge(
                                        ui,
                                        p,
                                        if dev.revoked { "已吊销" } else { "已配对" },
                                        if dev.revoked { Tone::Danger } else { Tone::Success },
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        if !dev.revoked && btn_ghost(ui, p, "吊销").clicked() {
                                            let _ = revoke_paired_device(&self.orch.state_dir, &dev.device_id);
                                            self.set_toast(format!("已吊销远端设备「{}」", dev.device_name));
                                        }
                                    });
                                });
                            }
                        }

                        // Memory Trust Boundary & External Event Isolation Inbox
                        ui.add_space(8.0);
                        hairline_divider(ui, p);
                        ui.add_space(6.0);
                        let evts = self.orch.list_external_events();
                        ui.label(
                            RichText::new(format!("记忆信任边界 & 外部事件隔离箱 ({} 条)", evts.len()))
                                .color(p.fg)
                                .strong()
                                .size(11.8),
                        );
                        ui.label(
                            RichText::new("所有来自 /v1/events 或外部 IM 的输入自动标记 external_untrusted，严禁未经主人确认直接写入永久记忆；已删规则自动进入 14 天防复活锁。")
                                .color(p.fg_subtle)
                                .size(10.6),
                        );
                        for e in evts.iter().take(3) {
                            ui.label(
                                RichText::new(format!("• [{}] {}", e.source, middle_ellipsis(&e.summary, 42)))
                                    .color(p.fg_muted)
                                    .size(10.6),
                            );
                        }
                    });
                });
                ui.add_space(16.0);
            });
    }
}
