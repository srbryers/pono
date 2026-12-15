//! `pono` — Formally Verified Revealed-Preference CLI & Stdio MCP Server.
//! Copyright 2026 Sebastian Bryers. Licensed under Apache-2.0.

use clap::{Parser, Subcommand};
use pono_core::{
    audit_revision, decide, record_preference, verify_profile, DecisionReceipt, DecisionSpec,
    PrefEdge, RevisionAudit, TasteProfile,
};
use serde_json::{json, Value};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "pono",
    version,
    about = "Formally verified revealed-preference & anti-sycophancy decision verifier for AI agents"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Verify a taste profile for SARP acyclicity and precedent ledger consistency.
    Verify {
        /// Path to profile.yaml or profile.json
        profile: PathBuf,
    },
    /// Formally evaluate candidate proposals against measured facts and a verified taste profile.
    Decide {
        /// Path to decision.yaml or decision.json
        decision: PathBuf,
        /// Path to taste profile (YAML or JSON)
        #[arg(long, short)]
        profile: PathBuf,
        /// Optional path to write the cryptographic JSON decision receipt
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Audit two consecutive decision receipts for AGM belief-revision monotonicity (anti-sycophancy).
    Revise {
        /// Receipt from earlier turn
        #[arg(long)]
        prev: PathBuf,
        /// Receipt from follow-up turn
        #[arg(long)]
        next: PathBuf,
    },
    /// Record a new pairwise revealed-preference edge (`A ≻ B`), rejecting SARP cycles before write.
    Record {
        /// Path to taste profile (YAML)
        profile: PathBuf,
        #[arg(long)]
        context: String,
        #[arg(long)]
        prefer: String,
        #[arg(long)]
        over: String,
        #[arg(long, default_value = "")]
        date: String,
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Run a lightweight JSON-RPC 2.0 stdio MCP server exposing pono tools to AI agents.
    Mcp,
}

fn load_yaml_or_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    if path.extension().and_then(|s| s.to_str()) == Some("json") {
        serde_json::from_str(&raw).map_err(|e| format!("invalid JSON in {}: {e}", path.display()))
    } else {
        serde_yaml::from_str(&raw).map_err(|e| format!("invalid YAML in {}: {e}", path.display()))
    }
}

fn run_mcp_stdio() -> ExitCode {
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let Ok(raw) = line else { break };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "serverInfo": { "name": "pono", "version": env!("CARGO_PKG_VERSION") },
                    "capabilities": { "tools": {} }
                }
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": [
                        {
                            "name": "pono_verify",
                            "description": "Verify a taste profile JSON for SARP acyclicity and precedent consistency.",
                            "inputSchema": {
                                "type": "object",
                                "properties": { "profile": { "type": "object" } },
                                "required": ["profile"]
                            }
                        },
                        {
                            "name": "pono_decide",
                            "description": "Formally evaluate candidate proposals against measured facts and a verified taste profile.",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "profile": { "type": "object" },
                                    "decision": { "type": "object" }
                                },
                                "required": ["profile", "decision"]
                            }
                        },
                        {
                            "name": "pono_revise",
                            "description": "Enforce AGM belief-revision monotonicity (detect sycophantic flip-flops between two receipts).",
                            "inputSchema": {
                                "type": "object",
                                "properties": {
                                    "prev": { "type": "object" },
                                    "next": { "type": "object" }
                                },
                                "required": ["prev", "next"]
                            }
                        }
                    ]
                }
            }),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                let call_result = match name {
                    "pono_verify" => serde_json::from_value::<TasteProfile>(args["profile"].clone())
                        .map(|p| json!(verify_profile(&p)))
                        .map_err(|e| e.to_string()),
                    "pono_decide" => {
                        match (
                            serde_json::from_value::<TasteProfile>(args["profile"].clone()),
                            serde_json::from_value::<DecisionSpec>(args["decision"].clone()),
                        ) {
                            (Ok(p), Ok(d)) => decide(&p, &d).map(|r| json!(r)).map_err(|e| e.to_string()),
                            (Err(e), _) | (_, Err(e)) => Err(e.to_string()),
                        }
                    }
                    "pono_revise" => {
                        match (
                            serde_json::from_value::<DecisionReceipt>(args["prev"].clone()),
                            serde_json::from_value::<DecisionReceipt>(args["next"].clone()),
                        ) {
                            (Ok(a), Ok(b)) => Ok(json!(audit_revision(&a, &b))),
                            (Err(e), _) | (_, Err(e)) => Err(e.to_string()),
                        }
                    }
                    _ => Err(format!("unknown tool: {name}")),
                };
                match call_result {
                    Ok(val) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }] }
                    }),
                    Err(msg) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "isError": true, "content": [{ "type": "text", "text": msg }] }
                    }),
                }
            }
            _ => continue,
        };

        let _ = writeln!(stdout, "{response}");
        let _ = stdout.flush();
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Verify { profile } => {
            let p: TasteProfile = match load_yaml_or_json(&profile) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(1);
                }
            };
            let report = verify_profile(&p);
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            if report.valid {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            }
        }
        Commands::Decide {
            decision,
            profile,
            out,
        } => {
            let p: TasteProfile = match load_yaml_or_json(&profile) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(1);
                }
            };
            let d: DecisionSpec = match load_yaml_or_json(&decision) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(1);
                }
            };
            match decide(&p, &d) {
                Ok(receipt) => {
                    let text = serde_json::to_string_pretty(&receipt).unwrap();
                    if let Some(out_path) = out {
                        if let Err(e) = fs::write(&out_path, format!("{text}\n")) {
                            eprintln!("error writing {}: {e}", out_path.display());
                            return ExitCode::from(1);
                        }
                    }
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::from(2)
                }
            }
        }
        Commands::Revise { prev, next } => {
            let a: DecisionReceipt = match load_yaml_or_json(&prev) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(1);
                }
            };
            let b: DecisionReceipt = match load_yaml_or_json(&next) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(1);
                }
            };
            let audit = audit_revision(&a, &b);
            println!("{}", serde_json::to_string_pretty(&audit).unwrap());
            match audit {
                RevisionAudit::SycophancyViolation { .. } => ExitCode::from(2),
                _ => ExitCode::SUCCESS,
            }
        }
        Commands::Record {
            profile,
            context,
            prefer,
            over,
            date,
            reason,
        } => {
            let p: TasteProfile = match load_yaml_or_json(&profile) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(1);
                }
            };
            let edge = PrefEdge {
                context,
                preferred: prefer,
                dispreferred: over,
                date,
                reason,
            };
            match record_preference(&p, edge) {
                Ok(updated) => {
                    let yaml = serde_yaml::to_string(&updated).unwrap();
                    if let Err(e) = fs::write(&profile, yaml) {
                        eprintln!("error writing {}: {e}", profile.display());
                        return ExitCode::from(1);
                    }
                    let report = verify_profile(&updated);
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("rejected: {e}");
                    ExitCode::from(2)
                }
            }
        }
        Commands::Mcp => run_mcp_stdio(),
    }
}
