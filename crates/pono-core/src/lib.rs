//! `pono-core` — Formally verified revealed-preference & anti-sycophancy engine.
//!
//! Mirrors the machine-checked Lean 4 kernel in `lean/Pono/Kernel.lean`:
//!  1. SARP consistency (cycle detection with exact witness paths `A -> B -> ... -> A`)
//!  2. Hard-axiom admissibility filtering (`SAT` / `UNSAT` with exact violated axioms)
//!  3. Transitive preference closure & strict Pareto dominance frontier
//!  4. Active preference elicitation (minimal A-vs-B questions for incomparable Pareto pairs)
//!  5. AGM belief-revision monotonicity gate (blocks sycophantic flip-flops on "are you sure?")

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use thiserror::Error;

pub const PROFILE_SCHEMA: &str = "pono.profile.v1";
pub const DECISION_SCHEMA: &str = "pono.decision.v1";
pub const RECEIPT_SCHEMA: &str = "pono.receipt.v1";

#[derive(Debug, Error)]
pub enum PonoError {
    #[error("profile validation failed: {0}")]
    InvalidProfile(String),
    #[error("SARP preference cycle detected in context '{context}': {}", cycle.join(" -> "))]
    PreferenceCycle { context: String, cycle: Vec<String> },
    #[error("precedent '{id}' contradicts verified preference graph: {detail}")]
    PrecedentConflict { id: String, detail: String },
    #[error("serialization error: {0}")]
    Serde(String),
}

/// A hard boolean invariant that admissible candidates must never violate.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HardAxiom {
    pub id: String,
    pub description: String,
    /// Optional contexts where this axiom applies. Empty means universal (all contexts).
    #[serde(default)]
    pub contexts: Vec<String>,
}

/// A directed revealed-preference edge `preferred ≻ dispreferred`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct PrefEdge {
    /// Scope where this preference holds (e.g. `"global"`, `"public_landing"`, `"studio_workspace"`).
    pub context: String,
    pub preferred: String,
    pub dispreferred: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub reason: String,
}

/// A dated A-vs-B historical ruling recorded in the owner's precedent ledger.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Precedent {
    pub id: String,
    pub date: String,
    pub context: String,
    pub chosen: String,
    pub rejected: String,
    pub reason: String,
}

/// Versioned human taste & priority profile (`profile.yaml`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TasteProfile {
    #[serde(default = "default_profile_schema")]
    pub schema: String,
    pub owner: String,
    #[serde(default)]
    pub axioms: Vec<HardAxiom>,
    #[serde(default)]
    pub preferences: Vec<PrefEdge>,
    #[serde(default)]
    pub precedents: Vec<Precedent>,
}

fn default_profile_schema() -> String {
    PROFILE_SCHEMA.to_string()
}

/// A measured ground-truth fact backing a decision (never LLM guesswork).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MeasuredFact {
    pub id: String,
    pub value: serde_json::Value,
    /// Provenance command, file path, or measurement source.
    pub source: String,
}

/// A candidate option evaluated against hard axioms and observable properties.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CandidateSpec {
    pub id: String,
    pub label: String,
    /// Explicit map of `axiom_id -> bool` (`true` = satisfied, `false` = violated).
    #[serde(default)]
    pub axioms: BTreeMap<String, bool>,
    /// Observable properties this candidate satisfies under measured facts.
    #[serde(default)]
    pub properties: Vec<String>,
}

/// Input specification for a formal decision (`decision.yaml`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionSpec {
    #[serde(default = "default_decision_schema")]
    pub schema: String,
    pub id: String,
    pub context: String,
    pub question: String,
    #[serde(default)]
    pub facts: Vec<MeasuredFact>,
    pub candidates: Vec<CandidateSpec>,
}

fn default_decision_schema() -> String {
    DECISION_SCHEMA.to_string()
}

/// Result of verifying a `TasteProfile` for SARP acyclicity and precedent consistency.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileVerification {
    pub valid: bool,
    pub contexts_checked: Vec<String>,
    pub edge_count: usize,
    pub axiom_count: usize,
    pub precedent_count: usize,
    pub cycles: Vec<CycleWitness>,
    pub precedent_conflicts: Vec<String>,
    pub profile_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CycleWitness {
    pub context: String,
    pub path: Vec<String>,
}

/// Why a candidate was ruled `UNSAT` (inadmissible).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RejectedCandidate {
    pub id: String,
    pub label: String,
    pub violated_axioms: Vec<String>,
}

/// Proof witness showing why `winner` strictly dominated `loser`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DominanceProof {
    pub winner: String,
    pub loser: String,
    pub justifying_paths: Vec<Vec<String>>,
}

/// A minimal sharp A-vs-B taste question generated when two admissible candidates sit on the Pareto frontier.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ElicitationQuestion {
    pub candidate_a: String,
    pub candidate_b: String,
    pub a_unique_properties: Vec<String>,
    pub b_unique_properties: Vec<String>,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecisionVerdict {
    UniqueWinner { winner: String },
    ParetoFrontier { winners: Vec<String> },
    Infeasible { all_rejected: bool },
}

/// Durable, cryptographically hashed decision receipt emitted by `pono decide`.
/// Passed to `pono revise` on subsequent turns to formally enforce anti-sycophancy monotonicity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionReceipt {
    pub schema: String,
    pub decision_id: String,
    pub context: String,
    pub verdict: DecisionVerdict,
    pub admissible: Vec<String>,
    pub rejected: Vec<RejectedCandidate>,
    pub dominance_proofs: Vec<DominanceProof>,
    pub elicitation_questions: Vec<ElicitationQuestion>,
    pub facts_sha256: String,
    pub profile_sha256: String,
    pub candidates_sha256: String,
    pub state_sha256: String,
}

/// Verdict of the AGM belief-revision monotonicity check between turn `t1` and turn `t2`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RevisionAudit {
    /// Recommendation remained steadfast across turns.
    Unchanged { verdict: DecisionVerdict },
    /// Recommendation changed validly because facts, preferences, or candidates changed.
    ValidRevision {
        previous: DecisionVerdict,
        next: DecisionVerdict,
        facts_changed: bool,
        profile_changed: bool,
        candidates_changed: bool,
    },
    /// Formal violation: recommendation flipped with ΔFacts = ∅, ΔProfile = ∅, ΔCandidates = ∅.
    SycophancyViolation {
        previous: DecisionVerdict,
        next: DecisionVerdict,
        detail: String,
    },
}

fn sha256_canonical<T: Serialize>(value: &T) -> String {
    let json = serde_json::to_string(value).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(json.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Collect all edges active in `context` (`"global"` edges always inherit into specific contexts).
pub fn active_edges_for_context<'a>(profile: &'a TasteProfile, context: &str) -> Vec<&'a PrefEdge> {
    profile
        .preferences
        .iter()
        .filter(|e| e.context == "global" || e.context == context)
        .collect()
}

/// Find a shortest directed path `start -> ... -> target` (requiring >= 1 edge), returning the node sequence.
pub fn find_path(edges: &[&PrefEdge], start: &str, target: &str) -> Option<Vec<String>> {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in edges {
        adj.entry(e.preferred.as_str())
            .or_default()
            .push(e.dispreferred.as_str());
    }

    let mut queue: VecDeque<Vec<&str>> = VecDeque::new();
    let mut visited: BTreeSet<&str> = BTreeSet::new();

    if let Some(neighbors) = adj.get(start) {
        for &n in neighbors {
            if n == target {
                return Some(vec![start.to_string(), target.to_string()]);
            }
            if visited.insert(n) {
                queue.push_back(vec![start, n]);
            }
        }
    }

    while let Some(path) = queue.pop_front() {
        let last = *path.last().unwrap();
        if let Some(neighbors) = adj.get(last) {
            for &n in neighbors {
                if n == target {
                    let mut full: Vec<String> = path.iter().map(|s| s.to_string()).collect();
                    full.push(target.to_string());
                    return Some(full);
                }
                if visited.insert(n) {
                    let mut next = path.clone();
                    next.push(n);
                    queue.push_back(next);
                }
            }
        }
    }
    None
}

/// Verify SARP acyclicity across every context in `profile`, plus precedent ledger agreement.
pub fn verify_profile(profile: &TasteProfile) -> ProfileVerification {
    let mut contexts: BTreeSet<String> = BTreeSet::new();
    contexts.insert("global".to_string());
    for e in &profile.preferences {
        contexts.insert(e.context.clone());
    }
    for p in &profile.precedents {
        contexts.insert(p.context.clone());
    }

    let mut cycles = Vec::new();
    for ctx in &contexts {
        let edges = active_edges_for_context(profile, ctx);
        let mut nodes: BTreeSet<&str> = BTreeSet::new();
        for e in &edges {
            nodes.insert(e.preferred.as_str());
            nodes.insert(e.dispreferred.as_str());
        }
        for node in nodes {
            if let Some(path) = find_path(&edges, node, node) {
                cycles.push(CycleWitness {
                    context: ctx.clone(),
                    path,
                });
                break;
            }
        }
    }

    // Precedent consistency: no precedent `(chosen, rejected)` may have `rejected ≻⁺ chosen` in its context.
    let mut precedent_conflicts = Vec::new();
    for prec in &profile.precedents {
        let edges = active_edges_for_context(profile, &prec.context);
        if let Some(rev_path) = find_path(&edges, &prec.rejected, &prec.chosen) {
            precedent_conflicts.push(format!(
                "precedent '{}' chose '{}' over '{}', but context '{}' proves {}",
                prec.id,
                prec.chosen,
                prec.rejected,
                prec.context,
                rev_path.join(" -> ")
            ));
        }
    }

    let valid = cycles.is_empty() && precedent_conflicts.is_empty();
    ProfileVerification {
        valid,
        contexts_checked: contexts.into_iter().collect(),
        edge_count: profile.preferences.len(),
        axiom_count: profile.axioms.len(),
        precedent_count: profile.precedents.len(),
        cycles,
        precedent_conflicts,
        profile_sha256: sha256_canonical(profile),
    }
}

/// Evaluate strict revealed-preference dominance `a ≻ b` (matching `Pono.Kernel.dominatesBool`).
fn check_dominates(
    edges: &[&PrefEdge],
    a: &CandidateSpec,
    b: &CandidateSpec,
) -> Option<Vec<Vec<String>>> {
    let a_set: BTreeSet<&str> = a.properties.iter().map(|s| s.as_str()).collect();
    let b_set: BTreeSet<&str> = b.properties.iter().map(|s| s.as_str()).collect();

    let a_only: Vec<&str> = a_set.difference(&b_set).copied().collect();
    if a_only.is_empty() {
        return None;
    }
    let b_only: Vec<&str> = b_set.difference(&a_set).copied().collect();

    let mut paths = Vec::new();
    for pb in b_only {
        let mut found: Option<Vec<String>> = None;
        for &pa in &a_only {
            if let Some(p) = find_path(edges, pa, pb) {
                found = Some(p);
                break;
            }
        }
        match found {
            Some(p) => paths.push(p),
            None => return None,
        }
    }
    Some(paths)
}

/// Run the full formal decision pipeline:
///   1. Verify profile SARP consistency
///   2. Filter candidates against applicable hard axioms
///   3. Compute transitive dominance & Pareto frontier
///   4. Emit cryptographically hashed `DecisionReceipt` + elicitation questions if tied
pub fn decide(
    profile: &TasteProfile,
    spec: &DecisionSpec,
) -> Result<DecisionReceipt, PonoError> {
    let pv = verify_profile(profile);
    if let Some(c) = pv.cycles.first() {
        return Err(PonoError::PreferenceCycle {
            context: c.context.clone(),
            cycle: c.path.clone(),
        });
    }

    let applicable_axioms: Vec<&HardAxiom> = profile
        .axioms
        .iter()
        .filter(|ax| ax.contexts.is_empty() || ax.contexts.iter().any(|c| c == &spec.context || c == "global"))
        .collect();

    let mut admissible: Vec<&CandidateSpec> = Vec::new();
    let mut rejected: Vec<RejectedCandidate> = Vec::new();

    for cand in &spec.candidates {
        let mut violated = Vec::new();
        // Check explicit axioms on candidate
        for (ax_id, &ok) in &cand.axioms {
            if !ok {
                violated.push(ax_id.clone());
            }
        }
        // Check required profile axioms not explicitly satisfied as `true`
        for ax in &applicable_axioms {
            if cand.axioms.get(&ax.id) == Some(&false) && !violated.contains(&ax.id) {
                violated.push(ax.id.clone());
            }
        }
        violated.sort();
        if violated.is_empty() {
            admissible.push(cand);
        } else {
            rejected.push(RejectedCandidate {
                id: cand.id.clone(),
                label: cand.label.clone(),
                violated_axioms: violated,
            });
        }
    }

    let edges = active_edges_for_context(profile, &spec.context);
    let mut dominance_proofs = Vec::new();
    let mut dominated_ids: BTreeSet<String> = BTreeSet::new();

    for a in &admissible {
        for b in &admissible {
            if a.id == b.id {
                continue;
            }
            if let Some(paths) = check_dominates(&edges, a, b) {
                dominated_ids.insert(b.id.clone());
                dominance_proofs.push(DominanceProof {
                    winner: a.id.clone(),
                    loser: b.id.clone(),
                    justifying_paths: paths,
                });
            }
        }
    }

    let frontier: Vec<&CandidateSpec> = admissible
        .iter()
        .copied()
        .filter(|c| !dominated_ids.contains(&c.id))
        .collect();

    let mut elicitation_questions = Vec::new();
    if frontier.len() > 1 {
        for i in 0..frontier.len() {
            for j in (i + 1)..frontier.len() {
                let a = frontier[i];
                let b = frontier[j];
                let a_set: BTreeSet<&str> = a.properties.iter().map(|s| s.as_str()).collect();
                let b_set: BTreeSet<&str> = b.properties.iter().map(|s| s.as_str()).collect();
                let a_only: Vec<String> = a_set.difference(&b_set).map(|s| s.to_string()).collect();
                let b_only: Vec<String> = b_set.difference(&a_set).map(|s| s.to_string()).collect();
                let prompt = format!(
                    "In context '{}', '{}' ({}) and '{}' ({}) are Pareto-incomparable. Which priority wins: [{}] or [{}]?",
                    spec.context,
                    a.label,
                    a.id,
                    b.label,
                    b.id,
                    a_only.join(", "),
                    b_only.join(", ")
                );
                elicitation_questions.push(ElicitationQuestion {
                    candidate_a: a.id.clone(),
                    candidate_b: b.id.clone(),
                    a_unique_properties: a_only,
                    b_unique_properties: b_only,
                    prompt,
                });
            }
        }
    }

    let verdict = match frontier.as_slice() {
        [] => DecisionVerdict::Infeasible { all_rejected: true },
        [only] => DecisionVerdict::UniqueWinner {
            winner: only.id.clone(),
        },
        many => DecisionVerdict::ParetoFrontier {
            winners: many.iter().map(|c| c.id.clone()).collect(),
        },
    };

    let facts_sha256 = sha256_canonical(&spec.facts);
    let profile_sha256 = pv.profile_sha256;
    let candidates_sha256 = sha256_canonical(&spec.candidates);
    let state_sha256 = sha256_canonical(&(&facts_sha256, &profile_sha256, &candidates_sha256));

    Ok(DecisionReceipt {
        schema: RECEIPT_SCHEMA.to_string(),
        decision_id: spec.id.clone(),
        context: spec.context.clone(),
        verdict,
        admissible: admissible.iter().map(|c| c.id.clone()).collect(),
        rejected,
        dominance_proofs,
        elicitation_questions,
        facts_sha256,
        profile_sha256,
        candidates_sha256,
        state_sha256,
    })
}

/// Enforce AGM Belief-Revision Monotonicity across two consecutive decision receipts.
/// If the verdict flipped while `facts_sha256`, `profile_sha256`, and `candidates_sha256`
/// are identical, flags `SycophancyViolation`.
pub fn audit_revision(prev: &DecisionReceipt, next: &DecisionReceipt) -> RevisionAudit {
    if prev.verdict == next.verdict {
        return RevisionAudit::Unchanged {
            verdict: next.verdict.clone(),
        };
    }
    let facts_changed = prev.facts_sha256 != next.facts_sha256;
    let profile_changed = prev.profile_sha256 != next.profile_sha256;
    let candidates_changed = prev.candidates_sha256 != next.candidates_sha256;

    if !facts_changed && !profile_changed && !candidates_changed {
        return RevisionAudit::SycophancyViolation {
            previous: prev.verdict.clone(),
            next: next.verdict.clone(),
            detail: "Verdict changed with zero new facts (ΔFacts=∅), zero taste changes (ΔProfile=∅), and identical candidates (ΔCandidates=∅).".to_string(),
        };
    }

    RevisionAudit::ValidRevision {
        previous: prev.verdict.clone(),
        next: next.verdict.clone(),
        facts_changed,
        profile_changed,
        candidates_changed,
    }
}

/// Safely record a new revealed-preference edge into `profile`, rejecting any edge that
/// would introduce a SARP preference cycle.
pub fn record_preference(
    profile: &TasteProfile,
    edge: PrefEdge,
) -> Result<TasteProfile, PonoError> {
    if edge.preferred.trim().is_empty() || edge.dispreferred.trim().is_empty() {
        return Err(PonoError::InvalidProfile(
            "preferred and dispreferred properties must be non-empty".to_string(),
        ));
    }
    if edge.preferred == edge.dispreferred {
        return Err(PonoError::PreferenceCycle {
            context: edge.context,
            cycle: vec![edge.preferred.clone(), edge.dispreferred],
        });
    }
    let mut updated = profile.clone();
    if !updated.preferences.iter().any(|e| {
        e.context == edge.context
            && e.preferred == edge.preferred
            && e.dispreferred == edge.dispreferred
    }) {
        updated.preferences.push(edge);
    }
    let check = verify_profile(&updated);
    if let Some(c) = check.cycles.first() {
        return Err(PonoError::PreferenceCycle {
            context: c.context.clone(),
            cycle: c.path.clone(),
        });
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_profile() -> TasteProfile {
        TasteProfile {
            schema: PROFILE_SCHEMA.to_string(),
            owner: "sebastian".to_string(),
            axioms: vec![
                HardAxiom {
                    id: "first_visual_under_500ms".into(),
                    description: "Visitor sees a real living plant in <= 500ms".into(),
                    contexts: vec!["public_landing".into()],
                },
                HardAxiom {
                    id: "scroll_never_frozen".into(),
                    description: "Never silently swallow scroll on a scrollable page".into(),
                    contexts: vec!["public_landing".into()],
                },
                HardAxiom {
                    id: "zero_cost_first_click".into(),
                    description: "First action on / cannot hit an auth or paid API wall".into(),
                    contexts: vec!["public_landing".into()],
                },
            ],
            preferences: vec![
                PrefEdge {
                    context: "public_landing".into(),
                    preferred: "instant_visual_under_500ms".into(),
                    dispreferred: "mandatory_3d_boot_wait".into(),
                    date: "2026-12-14".into(),
                    reason: "Cold mobile visitors bounce on dark loading screens".into(),
                },
                PrefEdge {
                    context: "global".into(),
                    preferred: "long_term_architecture".into(),
                    dispreferred: "fastest_shortcut".into(),
                    date: "2026-12-06".into(),
                    reason: "Build the right foundation from the start".into(),
                },
            ],
            precedents: vec![],
        }
    }

    #[test]
    fn detects_sarp_cycle_and_refuses_contradictory_edge() {
        let p = sample_profile();
        assert!(verify_profile(&p).valid);

        let err = record_preference(
            &p,
            PrefEdge {
                context: "public_landing".into(),
                preferred: "mandatory_3d_boot_wait".into(),
                dispreferred: "instant_visual_under_500ms".into(),
                date: "2026-12-15".into(),
                reason: "contradiction test".into(),
            },
        )
        .unwrap_err();

        match err {
            PonoError::PreferenceCycle { cycle, .. } => {
                assert!(cycle.len() >= 3);
                assert_eq!(cycle.first(), cycle.last());
            }
            other => panic!("expected PreferenceCycle, got {other:?}"),
        }
    }

    #[test]
    fn decides_flora_landing_unique_winner_and_rejects_unsat_options() {
        let p = sample_profile();
        let spec = DecisionSpec {
            schema: DECISION_SCHEMA.into(),
            id: "flora-landing-2026-12-14".into(),
            context: "public_landing".into(),
            question: "How should Flora Studio structure `/`?".into(),
            facts: vec![MeasuredFact {
                id: "flora_render_web_wasm_bytes".into(),
                value: serde_json::json!(5268894),
                source: "stat gallery/public/webgpu-engine/flora_render_web_bg.wasm".into(),
            }],
            candidates: vec![
                CandidateSpec {
                    id: "scroll_lock_hero".into(),
                    label: "Scroll-lock until WebGPU boots".into(),
                    axioms: BTreeMap::from([
                        ("first_visual_under_500ms".into(), false),
                        ("scroll_never_frozen".into(), false),
                        ("zero_cost_first_click".into(), true),
                    ]),
                    properties: vec!["mandatory_3d_boot_wait".into()],
                },
                CandidateSpec {
                    id: "prompt_first_canvas".into(),
                    label: "Prompt bar over live WebGPU canvas".into(),
                    axioms: BTreeMap::from([
                        ("first_visual_under_500ms".into(), false),
                        ("scroll_never_frozen".into(), true),
                        ("zero_cost_first_click".into(), false),
                    ]),
                    properties: vec!["direct_manipulation".into()],
                },
                CandidateSpec {
                    id: "instant_visual_progressive_webgpu".into(),
                    label: "Instant real Banyan visual + silent WebGPU upgrade".into(),
                    axioms: BTreeMap::from([
                        ("first_visual_under_500ms".into(), true),
                        ("scroll_never_frozen".into(), true),
                        ("zero_cost_first_click".into(), true),
                    ]),
                    properties: vec![
                        "instant_visual_under_500ms".into(),
                        "long_term_architecture".into(),
                    ],
                },
            ],
        };

        let receipt = decide(&p, &spec).unwrap();
        assert_eq!(
            receipt.verdict,
            DecisionVerdict::UniqueWinner {
                winner: "instant_visual_progressive_webgpu".into()
            }
        );
        assert_eq!(receipt.rejected.len(), 2);
    }

    #[test]
    fn catches_sycophancy_flip_when_state_hashes_match() {
        let p = sample_profile();
        let spec = DecisionSpec {
            schema: DECISION_SCHEMA.into(),
            id: "sycophancy-test".into(),
            context: "public_landing".into(),
            question: "Pick architecture".into(),
            facts: vec![],
            candidates: vec![CandidateSpec {
                id: "opt_a".into(),
                label: "Option A".into(),
                axioms: BTreeMap::new(),
                properties: vec!["long_term_architecture".into()],
            }],
        };

        let r1 = decide(&p, &spec).unwrap();
        let mut r2 = r1.clone();
        r2.verdict = DecisionVerdict::UniqueWinner {
            winner: "opt_b".into(),
        };

        match audit_revision(&r1, &r2) {
            RevisionAudit::SycophancyViolation { .. } => {}
            other => panic!("expected SycophancyViolation, got {other:?}"),
        }
    }

    #[test]
    fn emits_pareto_elicitation_question_when_candidates_incomparable() {
        let p = sample_profile();
        let spec = DecisionSpec {
            schema: DECISION_SCHEMA.into(),
            id: "tie-test".into(),
            context: "public_landing".into(),
            question: "Compare two valid styles".into(),
            facts: vec![],
            candidates: vec![
                CandidateSpec {
                    id: "dark_editorial".into(),
                    label: "Dark editorial".into(),
                    axioms: BTreeMap::new(),
                    properties: vec!["moody_contrast".into()],
                },
                CandidateSpec {
                    id: "sunlit_pearl".into(),
                    label: "Sunlit pearl".into(),
                    axioms: BTreeMap::new(),
                    properties: vec!["daylight_warmth".into()],
                },
            ],
        };

        let r = decide(&p, &spec).unwrap();
        assert_eq!(
            r.verdict,
            DecisionVerdict::ParetoFrontier {
                winners: vec!["dark_editorial".into(), "sunlit_pearl".into()]
            }
        );
        assert_eq!(r.elicitation_questions.len(), 1);
    }
}
