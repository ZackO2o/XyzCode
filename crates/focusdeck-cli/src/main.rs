//! XyzCode First-Class Pure-Rust CLI (`xyzcode`).
//!
//! Modular command dispatch:
//! - `cli_common.rs`: global flags (`--state-dir`, `--workspace`/`-C`), parsers, exit & vault helpers
//! - `cmd_ops.rs`: status, doctor, workspace, profession, mode, models, chat/run/side, git, rules, selftest
//! - `cmd_gateway.rs`: bank, oracle, pack, vault, gateway, pair, notify, mcp-client
//! - `cmd_knowledge.rs`: github, review, memory, lens, wellness, vocab
//! - `cmd_pet.rs`: pet, pet-float, metaverse
//! - `cmd_plugin.rs`: plugin marketplace

mod cli_common;
mod cmd_gateway;
mod cmd_knowledge;
mod cmd_ops;
mod cmd_pet;
mod cmd_plugin;

use anyhow::Result;
use cli_common::{fail_usage, parse_global_opts, resolve_existing_dir};
use focusdeck_core::orchestrator::FocusOrchestrator;

fn print_help() {
    println!("XyzCode CLI (100% Pure Rust v{})", env!("CARGO_PKG_VERSION"));
    println!("全局选项: [--state-dir <DIR>] [--workspace <DIR> | -C <DIR>] [--help | --version]");
    println!("环境变量: XYZCODE_STATE_DIR / FOCUSDECK_STATE_DIR (隔离状态库) | XYZCODE_VAULT_PASSPHRASE (保险箱主口令)");
    println!("子命令: status | doctor | workspace [show|set <dir>] | profession [list|set <id>] | mode [status|steward|direct]");
    println!("        run [--json] <prompt> | chat <msg> | side <q> | new-part [title] | recall <query>");
    println!("        bank [list|search|add|distill|pack|dedup|export|import] | bank-stats");
    println!("        memory [status|retain|recall|reflect|retract|restore|pages [slug]|sync|archeology|export|import|connect <agent>]");
    println!("        review [workspace|compare|estimate|delegate|scan [dir]]");
    println!("        github [status|token <pat|clear>|watch <owner/repo>|unwatch <owner/repo>|sync [--notify]|list [p0|p1|all|muted]|snooze <repo#n> [24h|7d]|mute <repo#n>|unmute <repo#n>|reset-mutes|user <login>|demo]");
    println!("        oracle [status|compare <prompt>|pack <target> [title]|queue <target> <cond> <cmd>] | queue <target> <on_success|on_fail|hold> <cmd> | draft-oracle <prompt>");
    println!("        pet [status|adopt <family> [name]|hatch|dex [family|all]|chest|code|jogress|feed-git|duck|visitor|skills|card|motto|badges|quiz|react|quests|metaverse] | pet-float [status|desktop|window|off]");
    println!("        selftest | mcp-client [list|import|probe] | rules | pr-draft | role [code|architect|debug|review|tdd] | arena | repomap");
    println!("        notify [inbox|policy|test] | wellness [status|break|snooze [min]|mute] | lens [list|set <id>|base <id>|clear|handbook|sync|ablation]");
    println!("        plugin [catalog [q]|list|audit <id-or-src>|install <id-or-src> [--allow-unreviewed] [--sandbox]|toggle <id>|export|remove <id>]");
    println!("        vocab [list|upgrade <draft>|lint <sample>|bible [get|set <text>|clear]]");
    println!("        pack [list|set <id> <always|manifest|off>] | vault [status|set|list|delete] | gateway [start [--port <N>]|token|tokens|revoke] | pair [code|list|revoke]");
    println!("        models [list|import-env] | drivers | worktrees | new-worktree <branch> [setup] | commit <msg>");
    println!("        update [--download] | export-settings [path] | import-settings [path] | decay | evolve | digest | telemetry | fork <turn> | gc-checkpoints [keep]");
}

#[tokio::main]
async fn main() -> Result<()> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_global_opts(&raw_args).unwrap_or_else(|e| fail_usage(&e));
    let args = opts.cmd_args;
    let cmd = args.first().map(String::as_str).unwrap_or("status");

    if matches!(cmd, "--version" | "-V" | "version") {
        println!("xyzcode v{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if matches!(cmd, "--help" | "-h" | "help") {
        print_help();
        return Ok(());
    }

    let resolved_ws = match opts.workspace_dir {
        Some(ref ws) => Some(resolve_existing_dir(ws).unwrap_or_else(|e| fail_usage(&e))),
        None => None,
    };
    let orch = FocusOrchestrator::open(opts.state_dir, resolved_ws.clone())?;
    if let Some(ref ws) = resolved_ws {
        if orch.workspace_dir() != *ws {
            orch.set_workspace_dir(ws)?;
        }
    }

    match cmd {
        "status" => cmd_ops::handle_status(&orch, &args),
        "doctor" => cmd_ops::handle_doctor(&orch, &args),
        "workspace" => cmd_ops::handle_workspace(&orch, &args)?,
        "profession" => cmd_ops::handle_profession(&orch, &args)?,
        "mode" => cmd_ops::handle_mode(&orch, &args)?,
        "chat" => cmd_ops::handle_chat(&orch, &args).await?,
        "run" => cmd_ops::handle_run(&orch, &args).await?,
        "side" | "btw" => cmd_ops::handle_side(&orch, &args).await,
        "new-part" => cmd_ops::handle_new_part(&orch, &args)?,
        "recall" => cmd_ops::handle_recall(&orch, &args),
        "models" => cmd_ops::handle_models(&orch, &args)?,
        "drivers" => cmd_ops::handle_drivers(&args),
        "telemetry" => cmd_ops::handle_telemetry(&orch, &args),
        "decay" => cmd_ops::handle_decay(&orch, &args),
        "evolve" => cmd_ops::handle_evolve(&orch, &args),
        "digest" => cmd_ops::handle_digest(&orch, &args),
        "fork" => cmd_ops::handle_fork(&orch, &args),
        "gc-checkpoints" => cmd_ops::handle_gc_checkpoints(&orch, &args),
        "worktrees" => cmd_ops::handle_worktrees(&orch, &args),
        "new-worktree" => cmd_ops::handle_new_worktree(&orch, &args),
        "commit" => cmd_ops::handle_commit(&orch, &args),
        "export-settings" => cmd_ops::handle_export_settings(&orch, &args)?,
        "import-settings" => cmd_ops::handle_import_settings(&orch, &args)?,
        "rules" => cmd_ops::handle_rules(&orch, &args),
        "pr-draft" => cmd_ops::handle_pr_draft(&orch, &args),
        "role" => cmd_ops::handle_role(&orch, &args),
        "arena" => cmd_ops::handle_arena(&orch, &args),
        "repomap" => cmd_ops::handle_repomap(&orch, &args),
        "selftest" => cmd_ops::handle_selftest(&orch, &args)?,
        "oracle" => cmd_gateway::handle_oracle(&orch, &args)?,
        "queue" => cmd_gateway::handle_queue(&orch, &args)?,
        "draft-oracle" => cmd_gateway::handle_draft_oracle(&orch, &args),
        "bank" => cmd_gateway::handle_bank(&orch, &args)?,
        "bank-stats" => cmd_gateway::handle_bank_stats(&orch, &args),
        "pack" => cmd_gateway::handle_pack(&orch, &args)?,
        "vault" => cmd_gateway::handle_vault(&orch, &args)?,
        "gateway" => cmd_gateway::handle_gateway(&orch, &args).await?,
        "pair" => cmd_gateway::handle_pair(&orch, &args)?,
        "notify" => cmd_gateway::handle_notify(&orch, &args),
        "mcp-client" => cmd_gateway::handle_mcp_client(&orch, &args)?,
        "pet" => cmd_pet::handle_pet_cmd(&orch, &args)?,
        "pet-float" => cmd_pet::handle_pet_float_cmd(&orch, &args)?,
        "github" => cmd_knowledge::handle_github_cmd(&orch, &args).await?,
        "review" => cmd_knowledge::handle_review_cmd(&orch, &args),
        "memory" => cmd_knowledge::handle_memory_cmd(&orch, &args)?,
        "lens" => cmd_knowledge::handle_lens_cmd(&orch, &args)?,
        "wellness" => cmd_knowledge::handle_wellness_cmd(&orch, &args),
        "plugin" => cmd_plugin::handle_plugin_cmd(&orch, &args)?,
        "vocab" => cmd_knowledge::handle_vocab_cmd(&orch, &args)?,
        "update" => {
            let want_dl = args.iter().any(|a| a == "--download" || a == "-d");
            match focusdeck_core::updater::check_github_latest_release(None).await {
                Ok(chk) => {
                    println!("Current: v{}", chk.current_version);
                    println!("Latest:  {} (update_available={})", chk.latest_tag, chk.has_update);
                    println!("Release: {}", chk.release_url);
                    if let Some(ref aname) = chk.asset_name {
                        println!("Asset:   {} ({:.2} MB)", aname, (chk.asset_size_bytes as f64) / 1_048_576.0);
                    }
                    if want_dl && chk.has_update {
                        match focusdeck_core::updater::download_and_verify_update(&chk, &orch.state_dir).await {
                            Ok(dl) => {
                                println!(
                                    "Downloaded: {} (sha256={} verified={})",
                                    dl.file_path.display(),
                                    dl.sha256_hex,
                                    dl.checksum_verified
                                );
                            }
                            Err(e) => eprintln!("Download failed: {}", e),
                        }
                    }
                }
                Err(e) => eprintln!("Update check failed: {}", e),
            }
        }
        _ => {
            eprintln!("未知子命令: `{}`", cmd);
            print_help();
            std::process::exit(2);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::cli_common::{
        is_help_flag, parse_gateway_bind_args, parse_global_opts, parse_positive_i64,
        parse_positive_u32, parse_positive_usize, parse_snooze_hours,
    };
    use std::path::PathBuf;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn global_opts_parse_state_dir_and_workspace_forms() {
        let g = parse_global_opts(&vec_s(&[
            "--state-dir", "/tmp/st", "-C", "/tmp/ws", "status",
        ]))
        .expect("should parse separate flags");
        assert_eq!(g.state_dir, Some(PathBuf::from("/tmp/st")));
        assert_eq!(g.workspace_dir, Some(PathBuf::from("/tmp/ws")));
        assert_eq!(g.cmd_args, vec_s(&["status"]));

        let g2 = parse_global_opts(&vec_s(&[
            "--state-dir=/tmp/s2",
            "--workspace=/tmp/w2",
            "gateway",
            "start",
            "--port",
            "17830",
        ]))
        .expect("should parse equals flags and preserve subcmd flags");
        assert_eq!(g2.state_dir, Some(PathBuf::from("/tmp/s2")));
        assert_eq!(g2.workspace_dir, Some(PathBuf::from("/tmp/w2")));
        assert_eq!(g2.cmd_args, vec_s(&["gateway", "start", "--port", "17830"]));
    }

    #[test]
    fn global_opts_reject_missing_values_and_unknown_flags() {
        assert!(parse_global_opts(&vec_s(&["--state-dir"])).is_err());
        assert!(parse_global_opts(&vec_s(&["-C"])).is_err());
        assert!(parse_global_opts(&vec_s(&["--workspace="])).is_err());
        assert!(parse_global_opts(&vec_s(&["--unknown-flag", "status"])).is_err());
        // Help/version remain valid top-level flags
        let h = parse_global_opts(&vec_s(&["--help"])).expect("help allowed");
        assert_eq!(h.cmd_args, vec_s(&["--help"]));
    }

    #[test]
    fn gateway_bind_parser_accepts_port_flags_and_rejects_invalid() {
        assert_eq!(parse_gateway_bind_args(&[]).unwrap(), "127.0.0.1:17830");
        assert_eq!(
            parse_gateway_bind_args(&vec_s(&["--port", "19410"])).unwrap(),
            "127.0.0.1:19410"
        );
        assert_eq!(
            parse_gateway_bind_args(&vec_s(&["-p", "8080"])).unwrap(),
            "127.0.0.1:8080"
        );
        assert_eq!(
            parse_gateway_bind_args(&vec_s(&["--port=17831"])).unwrap(),
            "127.0.0.1:17831"
        );
        assert_eq!(
            parse_gateway_bind_args(&vec_s(&["18000"])).unwrap(),
            "127.0.0.1:18000"
        );
        assert_eq!(
            parse_gateway_bind_args(&vec_s(&["--bind", "127.0.0.1:18001"])).unwrap(),
            "127.0.0.1:18001"
        );
        assert_eq!(
            parse_gateway_bind_args(&vec_s(&["127.0.0.1:18002"])).unwrap(),
            "127.0.0.1:18002"
        );

        assert!(parse_gateway_bind_args(&vec_s(&["--port"])).is_err());
        assert!(parse_gateway_bind_args(&vec_s(&["--port", "0"])).is_err());
        assert!(parse_gateway_bind_args(&vec_s(&["--port", "abc"])).is_err());
        assert!(parse_gateway_bind_args(&vec_s(&["--port", "70000"])).is_err());
        assert!(parse_gateway_bind_args(&vec_s(&["--bogus", "17830"])).is_err());
        assert!(parse_gateway_bind_args(&vec_s(&["not-an-addr"])).is_err());
    }

    #[test]
    fn numeric_and_snooze_validators_reject_invalid_inputs() {
        assert_eq!(parse_positive_u32("3", "turn").unwrap(), 3);
        assert!(parse_positive_u32("0", "turn").is_err());
        assert!(parse_positive_u32("invalid", "turn").is_err());

        assert_eq!(parse_positive_usize("12", "keep").unwrap(), 12);
        assert!(parse_positive_usize("0", "keep").is_err());
        assert!(parse_positive_usize("abc", "keep").is_err());

        assert_eq!(parse_positive_i64("30", "mins").unwrap(), 30);
        assert!(parse_positive_i64("-5", "mins").is_err());

        assert_eq!(parse_snooze_hours("24h").unwrap(), 24);
        assert_eq!(parse_snooze_hours("7d").unwrap(), 168);
        assert_eq!(parse_snooze_hours("12").unwrap(), 12);
        assert!(parse_snooze_hours("0h").is_err());
        assert!(parse_snooze_hours("abc").is_err());
        assert!(parse_snooze_hours("-3d").is_err());

        assert!(is_help_flag("--help"));
        assert!(is_help_flag("-h"));
        assert!(is_help_flag("help"));
        assert!(!is_help_flag("status"));
    }
}
