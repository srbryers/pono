import Pono.Kernel

open Pono

/-- Smoke & reference fixture runner matching `examples/flora-landing-decision.yaml`
    for cross-kernel verification against the Rust CLI. -/
def main : IO Unit := do
  let edges : List PrefEdge := [
    { preferred := "instant_visual_under_500ms", dispreferred := "mandatory_3d_boot_wait" },
    { preferred := "direct_manipulation", dispreferred := "extra_chrome" },
    { preferred := "long_term_architecture", dispreferred := "fastest_shortcut" }
  ]
  if hasCycleBool edges then
    IO.eprintln "ERROR: unexpected cycle in reference profile"
    IO.Process.exit 1

  let candidates : List Candidate := [
    { id := "scroll_lock_hero",
      axioms := [("first_visual_under_500ms", false), ("scroll_never_frozen", false), ("zero_cost_first_click", true)],
      properties := ["mandatory_3d_boot_wait"] },
    { id := "prompt_first_canvas",
      axioms := [("first_visual_under_500ms", false), ("scroll_never_frozen", true), ("zero_cost_first_click", false)],
      properties := ["direct_manipulation"] },
    { id := "instant_visual_progressive_webgpu",
      axioms := [("first_visual_under_500ms", true), ("scroll_never_frozen", true), ("zero_cost_first_click", true)],
      properties := ["instant_visual_under_500ms", "long_term_architecture"] }
  ]

  let verdict := decide { edges := edges, candidates := candidates }
  match verdict with
  | DecisionVerdict.uniqueWinner wid =>
    IO.println s!"PONO_LEAN_KERNEL_OK unique_winner={wid} sarp_consistent=true"
  | other =>
    IO.eprintln s!"ERROR: expected uniqueWinner, got {repr other}"
    IO.Process.exit 1
