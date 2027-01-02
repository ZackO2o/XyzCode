//! BYOK Model Providers, Live `/models` Discovery, Reasoning Effort, 5 External CLI Drivers & Guardrails.

use crate::state::FocusDeckApp;
use crate::theme::{apply_studio_theme, Palette};
use crate::widgets::{
    btn_ghost, btn_primary, btn_secondary, btn_tone, hairline_divider, page_header, pill_badge,
    studio_text_input, studio_toggle_row, surface_card, Tone,
};
use eframe::egui::{self, Align, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};
use focusdeck_core::agent::{
    fetch_provider_models, test_provider_connectivity,
};
use focusdeck_core::types::{provider_presets, ReasoningEffort};
use std::sync::{atomic::Ordering, Arc};

impl FocusDeckApp {    pub(super) fn render_providers_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        page_header(
            ui,
            p,
            "模型与驱动",
            "管理 API 提供商、本机 CLI 引擎、推理档位与无密便携配置",
            |ui| {
                if btn_secondary(ui, p, "导入环境变量 Key")
                    .on_hover_text("自动读取本机 DEEPSEEK_API_KEY / OPENAI_API_KEY / MINIMAX_API_KEY / GEMINI_API_KEY 等环境变量")
                    .clicked()
                {
                    match self.orch.import_env_providers() {
                        Ok(list) if !list.is_empty() => {
                            self.set_toast(format!("已从环境变量自动导入 {} 项：{}", list.len(), list.join("、")));
                        }
                        Ok(_) => self.set_toast("未检测到常见模型 API Key 环境变量"),
                        Err(e) => self.set_toast(format!("导入失败: {}", e)),
                    }
                }
                if btn_ghost(ui, p, "导出 settings.json")
                    .on_hover_text("导出无密便携配置 dotfiles（不含 API Key）")
                    .clicked()
                {
                    match self.orch.export_portable_settings(None) {
                        Ok(path) => self.set_toast(format!("已导出无密配置: {}", path.display())),
                        Err(e) => self.set_toast(format!("导出失败: {}", e)),
                    }
                }
                if btn_ghost(ui, p, "导入 settings.json").clicked() {
                    match self.orch.import_portable_settings(None) {
                        Ok(s) => {
                            self.dark_mode = s.ui_dark_mode;
                            self.palette = Palette::from_dark(self.dark_mode);
                            apply_studio_theme(ctx, &self.palette);
                            self.split_ratio = s.ui_split_ratio;
                            self.sidebar_open = s.ui_sidebar_open;
                            self.split_diff_open = s.ui_split_diff_open;
                            self.inspector_open = s.ui_inspector_open;
                            self.set_toast(format!("已还原便携配置（职业: {} · {}）", s.profession_id, s.reasoning_effort.label()));
                        }
                        Err(e) => self.set_toast(format!("导入失败: {}", e)),
                    }
                }
            },
        );
        let presets = provider_presets();
        egui::ScrollArea::vertical().show(ui, |ui| {
            surface_card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    let heading = if self.editing_prov_id.is_some() {
                        "1. 编辑 BYOK 模型提供商（留空 API Key 则保留原密钥）"
                    } else {
                        "1. 添加 / 更新 BYOK 模型提供商"
                    };
                    ui.label(RichText::new(heading).color(p.fg).strong().size(14.0));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if self.editing_prov_id.is_some() && btn_ghost(ui, p, "取消编辑").clicked() {
                            self.editing_prov_id = None;
                            self.prov_api_key.clear();
                        }
                        let is_fetching = self.fetching_models.load(Ordering::SeqCst);
                        let fetch_lbl = if is_fetching { "拉取中..." } else { "拉取可用模型 (/models)" };
                        if btn_secondary(ui, p, fetch_lbl)
                            .on_hover_text("向当前 Base URL 发起 GET /models 自动发现可用模型 ID")
                            .clicked()
                            && !is_fetching
                        {
                            let base = self.prov_base_url.clone();
                            let key = if self.prov_api_key.trim().is_empty() {
                                self.editing_prov_id
                                    .as_deref()
                                    .and_then(|eid| self.orch.store.list_providers().into_iter().find(|x| x.id == eid))
                                    .map(|x| x.api_key)
                                    .unwrap_or_default()
                            } else {
                                self.prov_api_key.clone()
                            };
                            let fetched = Arc::clone(&self.fetched_models);
                            let flag = Arc::clone(&self.fetching_models);
                            let toast = Arc::clone(&self.toast);
                            let c = ctx.clone();
                            flag.store(true, Ordering::SeqCst);
                            self.rt.spawn(async move {
                                let res = fetch_provider_models(&base, &key).await;
                                flag.store(false, Ordering::SeqCst);
                                match res {
                                    Ok(ids) => {
                                        let cnt = ids.len();
                                        if let Ok(mut fm) = fetched.lock() {
                                            *fm = ids;
                                        }
                                        if let Ok(mut t) = toast.lock() {
                                            *t = Some(format!("已从端点拉取 {} 个可用模型，点击下方标签快速填入！", cnt));
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut t) = toast.lock() {
                                            *t = Some(format!("拉取失败: {}", e));
                                        }
                                    }
                                }
                                c.request_repaint();
                            });
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (i, pr) in presets.iter().enumerate() {
                        let resp = if self.prov_preset_idx == i { btn_primary(ui, p, pr.name) } else { btn_secondary(ui, p, pr.name) };
                        if resp.clicked() {
                            self.prov_preset_idx = i;
                            if pr.kind == focusdeck_core::types::ProviderKind::Custom {
                                self.prov_name.clear();
                                self.prov_base_url.clear();
                                self.prov_model.clear();
                                self.prov_fast_model.clear();
                            } else {
                                self.prov_name = pr.name.into();
                                self.prov_base_url = pr.base_url.into();
                                self.prov_model = pr.default_model.into();
                                self.prov_fast_model = pr.fast_model.into();
                            }
                        }
                    }
                });
                ui.add_space(10.0);
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new("显示名称").color(p.fg_muted).size(11.8));
                    studio_text_input(&mut cols[0], p, &mut self.prov_name, "DeepSeek / MiniMax", false, f32::INFINITY);
                    cols[1].label(RichText::new("API Key（外部密钥代理隔离存储）").color(p.fg_muted).size(11.8));
                    let key_hint = if self.editing_prov_id.is_some() {
                        "留空则保留当前已存密钥，或填入新 Key"
                    } else if presets[self.prov_preset_idx].requires_key {
                        "sk-..."
                    } else {
                        "本地 Ollama / 无鉴权端点可留空"
                    };
                    studio_text_input(&mut cols[1], p, &mut self.prov_api_key, key_hint, true, f32::INFINITY);
                });
                ui.add_space(8.0);
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new("Base URL（兼容 OpenAI /v1 协议）").color(p.fg_muted).size(11.8));
                    studio_text_input(&mut cols[0], p, &mut self.prov_base_url, "https://api.deepseek.com/v1", false, f32::INFINITY);
                    cols[1].label(RichText::new("旗舰主力模型 / 快速轻量模型").color(p.fg_muted).size(11.8));
                    cols[1].columns(2, |mcols| {
                        studio_text_input(&mut mcols[0], p, &mut self.prov_model, "旗舰模型 ID", false, f32::INFINITY);
                        studio_text_input(&mut mcols[1], p, &mut self.prov_fast_model, "轻量模型 ID", false, f32::INFINITY);
                    });
                });

                // Discovered models clickable chips (from live GET /models)
                let discovered = self.fetched_models.lock().map(|m| m.clone()).unwrap_or_default();
                if !discovered.is_empty() {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("远端发现 {} 个模型（点击设旗舰 · 右键设轻量）：", discovered.len())).color(p.fg_subtle).size(11.0));
                        if btn_ghost(ui, p, "清空列表").clicked() {
                            if let Ok(mut fm) = self.fetched_models.lock() {
                                fm.clear();
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for mid in discovered.iter().take(18) {
                            let r = btn_secondary(ui, p, mid);
                            if r.clicked() {
                                self.prov_model = mid.clone();
                                self.set_toast(format!("已设为旗舰模型: {}", mid));
                            } else if r.secondary_clicked() {
                                self.prov_fast_model = mid.clone();
                                self.set_toast(format!("已设为轻量模型: {}", mid));
                            }
                        }
                    });
                }

                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    ui.checkbox(&mut self.prov_is_default, "设为默认主力提供商");
                    ui.add_space(8.0);
                    // XyzCode Custom Reasoning Effort selector (6 levels)
                    ui.label(RichText::new("思考强度:").color(p.fg_muted).size(11.6));
                    let cur_eff = self.orch.reasoning_effort();
                    for eff in ReasoningEffort::all() {
                        let r = if cur_eff == *eff {
                            btn_primary(ui, p, eff.short_label())
                        } else {
                            btn_ghost(ui, p, eff.short_label())
                        };
                        if r.on_hover_text(eff.desc()).clicked() {
                            let _ = self.orch.set_reasoning_effort(*eff);
                            self.set_toast(format!("思考强度已设为：{}（{}）", eff.short_label(), eff.desc()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let save_lbl = if self.editing_prov_id.is_some() { "更新提供商配置" } else { "保存提供商配置" };
                        if btn_primary(ui, p, save_lbl).clicked() {
                            let preset = &presets[self.prov_preset_idx];
                            let effective_name = if self.prov_name.trim().is_empty() {
                                self.prov_base_url
                                    .trim()
                                    .trim_start_matches("https://")
                                    .trim_start_matches("http://")
                                    .split('/')
                                    .next()
                                    .filter(|h| !h.is_empty())
                                    .map(String::from)
                                    .unwrap_or_else(|| "自定义模型".into())
                            } else {
                                self.prov_name.trim().to_string()
                            };
                            if self.prov_base_url.trim().is_empty() || self.prov_model.trim().is_empty() {
                                self.set_toast("Base URL 与旗舰模型 ID 不能为空");
                            } else if self.editing_prov_id.is_none() && preset.requires_key && self.prov_api_key.trim().is_empty() {
                                self.set_toast(format!("「{}」需要填写 API Key（本地离线模型请选择 Ollama）", preset.name));
                            } else if let Some(eid) = self.editing_prov_id.clone() {
                                match self.orch.update_provider(
                                    &eid,
                                    preset.kind,
                                    effective_name,
                                    self.prov_base_url.clone(),
                                    self.prov_api_key.clone(),
                                    self.prov_model.clone(),
                                    self.prov_fast_model.clone(),
                                    self.prov_is_default,
                                ) {
                                    Ok(cfg) => {
                                        self.editing_prov_id = None;
                                        self.prov_api_key.clear();
                                        self.set_toast(format!("已更新模型提供商「{}」", cfg.name));
                                    }
                                    Err(e) => self.set_toast(format!("更新失败: {}", e)),
                                }
                            } else {
                                match self.orch.save_provider(
                                    preset.kind,
                                    effective_name,
                                    self.prov_base_url.clone(),
                                    self.prov_api_key.clone(),
                                    self.prov_model.clone(),
                                    self.prov_fast_model.clone(),
                                    self.prov_is_default,
                                ) {
                                    Ok(cfg) => {
                                        self.prov_api_key.clear();
                                        self.set_toast(format!("已保存模型提供商「{}」", cfg.name));
                                    }
                                    Err(e) => self.set_toast(format!("保存失败: {}", e)),
                                }
                            }
                        }
                    });
                });
            });

            let provs = self.orch.store.list_providers();
            if !provs.is_empty() {
                ui.add_space(10.0);
                surface_card(ui, p, |ui| {
                    ui.label(RichText::new(format!("已配置 BYOK 提供商 ({})", provs.len())).color(p.fg_muted).strong().size(12.2));
                    ui.add_space(6.0);
                    for (idx, pr) in provs.iter().enumerate() {
                        if idx > 0 {
                            hairline_divider(ui, p);
                            ui.add_space(6.0);
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                            ui.label(RichText::new(&pr.name).color(p.fg).strong().size(13.0));
                            if pr.is_default {
                                pill_badge(ui, p, "默认主力", Tone::Success);
                            }
                            pill_badge(ui, p, &pr.masked_key(), Tone::Neutral);
                            ui.label(RichText::new(format!("{} / {}", pr.default_model, pr.fast_model)).monospace().color(p.fg_muted).size(11.2));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if btn_tone(ui, p, "删除", Tone::Danger).clicked() {
                                    if self.editing_prov_id.as_deref() == Some(pr.id.as_str()) {
                                        self.editing_prov_id = None;
                                    }
                                    let _ = self.orch.store.delete_provider(&pr.id);
                                    self.set_toast(format!("已删除提供商「{}」", pr.name));
                                }
                                if btn_secondary(ui, p, "编辑").clicked() {
                                    self.editing_prov_id = Some(pr.id.clone());
                                    if let Some(pidx) = presets.iter().position(|x| x.kind == pr.kind) {
                                        self.prov_preset_idx = pidx;
                                    }
                                    self.prov_name = pr.name.clone();
                                    self.prov_base_url = pr.base_url.clone();
                                    self.prov_api_key.clear();
                                    self.prov_model = pr.default_model.clone();
                                    self.prov_fast_model = pr.fast_model.clone();
                                    self.prov_is_default = pr.is_default;
                                    self.set_toast(format!("已载入「{}」进入编辑模式", pr.name));
                                }
                                if !pr.is_default && btn_secondary(ui, p, "设为主力").clicked() {
                                    let _ = self.orch.set_default_provider(&pr.id);
                                    self.set_toast(format!("已将「{}」设为默认主力提供商", pr.name));
                                }
                                if btn_secondary(ui, p, "连通测试").clicked() {
                                    let pr_c = pr.clone();
                                    let toast = Arc::clone(&self.toast);
                                    let c = ctx.clone();
                                    self.rt.spawn(async move {
                                        let r = test_provider_connectivity(&pr_c).await;
                                        if let Ok(mut t) = toast.lock() {
                                            *t = Some(match r {
                                                Ok(info) => format!("「{}」连通正常 ({})", pr_c.name, info),
                                                Err(e) => format!("「{}」连通失败: {}", pr_c.name, e),
                                            });
                                        }
                                        c.request_repaint();
                                    });
                                }
                            });
                        });
                        ui.label(RichText::new(&pr.base_url).monospace().color(p.fg_subtle).size(10.6));
                        ui.add_space(4.0);
                    }
                });
            }

            ui.add_space(10.0);
            surface_card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("2. 本机外部 CLI 驱动（统一调度本机终端 Agent：dsh / claude / codex / gemini / agy / opencode）").color(p.fg).strong().size(13.6));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let probing = self.cli_probing.load(Ordering::SeqCst);
                        let lbl = if probing { "探测中..." } else { "重新探测" };
                        if btn_secondary(ui, p, lbl).clicked() && !probing {
                            let flag = Arc::clone(&self.cli_probing);
                            flag.store(true, Ordering::SeqCst);
                            self.spawn_bg_io(
                                ctx,
                                Some("正在后台扫描本机外部 CLI 驱动...".into()),
                                false,
                                move |orch| {
                                    let customs = orch.custom_cli_agents();
                                    let found = focusdeck_core::agent::discover_cli_drivers_with_custom(&customs);
                                    let ready_n = found.iter().filter(|d| d.installed).count();
                                    let total_n = found.len();
                                    if let Ok(mut d) = orch.cli_drivers.lock() {
                                        *d = found;
                                    }
                                    flag.store(false, Ordering::SeqCst);
                                    Some(format!("本机 CLI 驱动扫描完成：{} / {} 已就绪", ready_n, total_n))
                                },
                            );
                        }
                    });
                });
                ui.add_space(6.0);
                let drivers = self.orch.cli_drivers.lock().map(|d| d.clone()).unwrap_or_default();
                for pair in drivers.chunks(2) {
                    ui.columns(2, |cols| {
                        for (ci, d) in pair.iter().enumerate() {
                            Frame::NONE
                                .fill(p.card_elevated)
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .inner_margin(Margin::same(10))
                                .show(&mut cols[ci], |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&d.name).color(p.fg).strong());
                                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                                pill_badge(ui, p, if d.installed { "已就绪" } else { "未安装" }, if d.installed { Tone::Success } else { Tone::Neutral });
                                            });
                                        });
                                        ui.add_space(2.0);
                                        let sub = d.resolved_path.as_deref().unwrap_or(&d.tagline);
                                        ui.label(RichText::new(sub).color(p.fg_muted).size(11.2));
                                    });
                                });
                        }
                    });
                    ui.add_space(6.0);
                }

                // Custom / Generic ACP CLI Agent Registration Slot (Zero shell expansion!)
                ui.add_space(4.0);
                hairline_divider(ui, p);
                ui.add_space(8.0);
                ui.label(
                    RichText::new("自定义 / 通用 ACP 本地 CLI 驱动槽（任意新终端 Agent 即插即用，零 Shell 注入）")
                        .color(p.fg)
                        .strong()
                        .size(12.2),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    studio_text_input(ui, p, &mut self.custom_cli_name, "名称 (如 Kiro / Pi)", false, 140.0);
                    studio_text_input(ui, p, &mut self.custom_cli_cmd, "命令 (如 kiro-cli)", false, 140.0);
                    studio_text_input(ui, p, &mut self.custom_cli_args, "参数 (用 {prompt} 占位)", false, 190.0);
                    ui.checkbox(&mut self.custom_cli_is_acp, "ACP");
                    if btn_secondary(ui, p, "+ 注册驱动").clicked() && !self.custom_cli_cmd.trim().is_empty() {
                        let cmd_s = self.custom_cli_cmd.trim().to_string();
                        let name_s = if self.custom_cli_name.trim().is_empty() {
                            cmd_s.clone()
                        } else {
                            self.custom_cli_name.trim().to_string()
                        };
                        let id_s: String = cmd_s
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                            .collect::<String>()
                            .to_ascii_lowercase();
                        let args_vec: Vec<String> = self
                            .custom_cli_args
                            .split_whitespace()
                            .map(String::from)
                            .collect();
                        let spec = focusdeck_core::t3_powerpack::CustomCliAgentSpec {
                            id: if id_s.is_empty() { "custom-cli".into() } else { id_s },
                            name: name_s.clone(),
                            command: cmd_s,
                            args: args_vec,
                            is_acp: self.custom_cli_is_acp,
                            tagline: "用户自定义 / ACP 本地 Agent".into(),
                        };
                        if self.orch.save_custom_cli_agent(spec).is_ok() {
                            let found = focusdeck_core::agent::discover_cli_drivers_with_custom(&self.orch.custom_cli_agents());
                            if let Ok(mut d) = self.orch.cli_drivers.lock() {
                                *d = found;
                            }
                            self.custom_cli_name.clear();
                            self.custom_cli_cmd.clear();
                            self.set_toast(format!("已注册本地 CLI 驱动「{}」", name_s));
                        }
                    }
                });
                let customs = self.orch.custom_cli_agents();
                if !customs.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for c in &customs {
                            pill_badge(ui, p, &format!("{} ({})", c.name, c.command), Tone::Brand);
                            if btn_ghost(ui, p, "×").clicked() {
                                let _ = self.orch.remove_custom_cli_agent(&c.id);
                            }
                        }
                    });
                }
            });

            ui.add_space(10.0);
            // Dedicated Fast Auxiliary Engine + 7-Ecosystem Local Skill Auto-Discovery
            ui.columns(2, |cols| {
                surface_card(&mut cols[0], p, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("极速文本副引擎（省 80% 杂项 Token）").color(p.fg).strong().size(13.0));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.checkbox(&mut self.aux_engine_enabled, "启用");
                        });
                    });
                    ui.label(
                        RichText::new("起标题 / 写 Commit / 生成 PR 摘要 / 记忆提纯走本地 Ollama 或 Flash，主力旗舰专心写代码。")
                            .color(p.fg_muted)
                            .size(11.0),
                    );
                    ui.add_space(6.0);
                    studio_text_input(ui, p, &mut self.aux_engine_url, "http://localhost:11434/v1", false, f32::INFINITY);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        studio_text_input(ui, p, &mut self.aux_engine_model, "模型名 (如 qwen2.5:7b)", false, (ui.available_width() - 126.0).max(100.0));
                        if btn_primary(ui, p, "保存副引擎").clicked() {
                            let cfg = focusdeck_core::t3_powerpack::FastAuxEngineConfig {
                                enabled: self.aux_engine_enabled,
                                base_url: self.aux_engine_url.trim().to_string(),
                                model: self.aux_engine_model.trim().to_string(),
                                api_key: self.aux_engine_key.trim().to_string(),
                            };
                            if self.orch.save_fast_aux_engine(&cfg).is_ok() {
                                self.set_toast(format!("已保存极速副引擎：{} ({})", cfg.model, if cfg.enabled { "已启用" } else { "已暂停" }));
                            }
                        }
                    });
                });

                surface_card(&mut cols[1], p, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("跨生态本机技能发现 ({})", self.local_skills_cache.len()))
                                .color(p.fg)
                                .strong()
                                .size(13.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if btn_ghost(ui, p, "↻ 扫描").clicked() {
                                self.local_skills_cache = self.orch.discover_all_local_skills();
                                self.set_toast(format!("已扫描 7 大生态目录：共发现 {} 项 SKILL.md", self.local_skills_cache.len()));
                            }
                        });
                    });
                    ui.label(
                        RichText::new("零迁移自动发现 .agents / .claude / .gemini / .cursor / .opencode / .xyzcode 技能。")
                            .color(p.fg_muted)
                            .size(11.0),
                    );
                    ui.add_space(5.0);
                    if self.local_skills_cache.is_empty() {
                        ui.label(RichText::new("当前工作区及用户目录暂未发现 SKILL.md").color(p.fg_subtle).size(10.8));
                    } else {
                        for sk in self.local_skills_cache.iter().take(4) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                pill_badge(ui, p, &sk.ecosystem, Tone::Neutral);
                                ui.label(RichText::new(&sk.name).color(p.fg).strong().size(11.2));
                            });
                            ui.add_space(3.0);
                        }
                    }
                });
            });

            ui.add_space(10.0);
            let mut g = self.orch.store.get_guardrails();
            let mut changed = false;
            surface_card(ui, p, |ui| {
                ui.label(RichText::new("3. 核心护栏与金矿开关").color(p.fg).strong().size(14.0));
                ui.add_space(6.0);
                changed |= studio_toggle_row(ui, p, "金矿 #1 · 既有测试防作弊硬锁", "禁止修改 Git HEAD 已存在的老测试来骗取绿灯 (#10)", &mut g.protect_existing_tests);
                hairline_divider(ui, p);
                changed |= studio_toggle_row(ui, p, "金矿 #1 · 契约越界机检", "自动拦截修改任务契约之外的文件 (#01)", &mut g.enforce_contract_files);
                hairline_divider(ui, p);
                changed |= studio_toggle_row(ui, p, "高危操作硬拦截", "阻止 rm -rf / force push / publish 与凭据直读", &mut g.enforce_high_stakes);
                hairline_divider(ui, p);
                changed |= studio_toggle_row(ui, p, "并发同仓自动 Git Worktree 物理隔离", "多后台任务同仓防 #16 并发踩踏", &mut g.auto_worktree_on_overlap);
                hairline_divider(ui, p);
                changed |= studio_toggle_row(ui, p, "L2 拍板卡原生 OS 桌面通知", "通过验真的交付与红线拦截弹出桌面提醒", &mut g.desktop_popup_enabled);
            });
            if changed {
                let _ = self.orch.store.save_guardrails(&g);
                self.set_toast("已保存护栏策略");
            }
        });
    }

}
