import Proofs.Choices
import Proofs.RegisterFacts

/-! Observable results at a control-flow join. Origins are source positions
and alternatives are sets of possible words. No representation of a graph
or its storage is assumed. -/
namespace Snapshots
open RegisterFacts Choices

-- Repeated arrival of the same information cannot spend more of the
-- alternative budget, even at the limit. Unknown is also idempotent.
theorem repeated (budget : Nat) (values : Values)
    (valid : ∀ xs, values = some xs → xs.Nodup ∧ xs.length ≤ budget)
    (origins : List Nat) (c : Option Nat) :
    agree c c = c ∧
    (∀ i, i ∈ origins ++ origins ↔ i ∈ origins) ∧
    (∀ x, possible x (join budget values values) ↔ possible x values) := by
  refine ⟨by simp [agree], by simp, ?_⟩
  cases values with
  | none => simp [join]
  | some xs =>
    obtain ⟨clean, bound⟩ := valid xs rfl
    have cost := distinct_cost xs xs xs clean (by simp)
    have eq : join budget (some xs) (some xs) = some (union xs xs) := by
      simp [join, cost, bound]
    intro x
    rw [eq, possible, (join_exact eq).2.2]
    simp

-- Two arms write a whole register independently. Replacing its low
-- field after convergence retains both possible high fields.
def alternatives (a b : Nat) : List Nat :=
  if a = b then [a] else [min a b, max a b]

theorem arm_values (a b n : Nat) : n ∈ alternatives a b ↔ n = a ∨ n = b := by
  unfold alternatives
  split <;> simp <;> omega

theorem partial_values (a b n x : Nat) :
    x ∈ alternatives (replace 256 a n) (replace 256 b n) ↔
      ∃ y ∈ alternatives a b, x = replace 256 y n := by
  simp only [arm_values]
  grind

end Snapshots
