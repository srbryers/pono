# Pono

[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

**Formally verified revealed-preference & anti-sycophancy decision verifier for AI agents.**

*Pono* (Te Reo Māori: *truth, integrity, steadfastness*) stops AI agents from guessing your taste, hallucinating tradeoffs, or flipping their recommendation the moment you ask *"are you sure?"*

Instead of unenforceable prompt instructions (*"be confident"*), Pono pairs a **machine-checked Lean 4 proof kernel** (zero `sorry`, zero external dependencies) with a **sub-millisecond Rust CLI & stdio MCP server** that checks every agent proposal against measured facts and your versioned taste profile.

```mermaid
flowchart LR
    F["Measured Facts (repo / runtime)"] --> D["pono decide"]
    P["Taste Profile (SARP-verified DAG)"] --> D
    C["Candidate Proposals"] --> D
    D -->|"All axioms violated"| I["INFEASIBLE + relaxation set"]
    D -->|"Strict dominance"| W["UNIQUE WINNER + proof witness + SHA-256 receipt"]
    D -->|"Incomparable winners"| Q["PARETO FRONTIER + minimal A-vs-B taste question"]
    W -->|"Next turn ('are you sure?')"| R["pono revise (AGM Monotonicity Gate)"]
    R -->|"ΔFacts=∅ & ΔProfile=∅ & flip"| S["EXIT 2: SYCOPHANCY VIOLATION"]
```

## Formally Verified Guarantees (`lean/Pono/Kernel.lean`)

Every theorem compiles cleanly in **Lean 4.15.0** with zero `sorry` and zero unproven axioms:

| Theorem | What it proves |
|---|---|
| `sarp_asymmetric` & `sarp_no_self_edge` | Under Strong Axiom of Revealed Preference (SARP) consistency, transitive revealed preference (`A ≻⁺ B`) is strictly asymmetric and cycle-free. |
| `admissible_sound` | Every candidate surviving hard-axiom filtering satisfies every declared invariant (`SAT` soundness). |
| `dominates_irreflexive` & `unique_winner_admissible` | Strict revealed-preference dominance is irreflexive, and every `uniqueWinner` is provably admissible. |
| `monotonicity_anti_sycophancy` | **AGM Belief-Revision Monotonicity:** If `decide(s1) ≠ decide(s2)`, then `s1.edges ≠ s2.edges ∨ s1.candidates ≠ s2.candidates`. Changing a recommendation with zero new facts and zero preference changes is mathematically impossible. |

## Quickstart

### 1. Verify the Lean 4 Formal Kernel
```bash
cd lean
lake build
lake env lean --run Main.lean
```

### 2. Build & Run the Rust CLI
```bash
cargo test

# Verify your taste profile has zero SARP preference cycles or precedent conflicts
cargo run -p pono-cli -- verify examples/taste-profile.yaml

# Run a formal decision with measured facts and emit a cryptographic receipt
cargo run -p pono-cli -- decide examples/landing-decision.yaml \
  --profile examples/taste-profile.yaml \
  --out /tmp/receipt-turn1.json

# Audit a follow-up turn for sycophantic flip-flopping (exits 2 on violation!)
cargo run -p pono-cli -- revise --prev /tmp/receipt-turn1.json --next /tmp/receipt-turn2.json

# Record a new pairwise preference (automatically refuses cycles before writing!)
cargo run -p pono-cli -- record examples/taste-profile.yaml \
  --context public_landing \
  --prefer instant_visual_under_500ms \
  --over mandatory_3d_boot_wait \
  --date 2026-12-14 \
  --reason "Cold mobile visitors bounce on dark loading screens"
```

### 3. Connect as an MCP Server (Claude Code / Codex / Antigravity)
```json
{
  "mcpServers": {
    "pono": {
      "command": "pono",
      "args": ["mcp"]
    }
  }
}
```
Exposes `pono_verify`, `pono_decide`, and `pono_revise` over JSON-RPC 2.0 stdio.

## Why Not Scalar Utility Scores?
Turning subjective taste into arbitrary numbers (`elegance = 8.4`) invites reward hacking. Pono keeps preferences strictly **ordinal and context-scoped** (`A ≻ B` in `public_landing`, `C ≻ D` in `studio_workspace`). When two admissible options trade off unranked properties, Pono refuses to guess — it returns the **Pareto frontier** and the exact A-vs-B question needed to grow your preference graph.

## License
Licensed under the **Apache License, Version 2.0**. See [LICENSE](LICENSE).
