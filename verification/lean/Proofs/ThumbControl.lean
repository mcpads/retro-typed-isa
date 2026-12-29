import Proofs.ArmGuard
import Proofs.ThumbMultiply

/-! DDI 0100I A7.1.13. B<cond> selects an edge. Both destinations
observe the same incoming NZCV, and the branch itself always executes.
Only condition fields 0..13 belong to this Thumb encoding. -/
namespace ThumbControl
open Arm.Predicate Arm.Guard

abbrev Code := Fin 14
def condition (cc : Code) : Condition := ⟨cc.val, by omega⟩

def arm (cc : Code) (jump : Bool) (fs : List Flags) :=
  fs.filter fun f => taken (condition cc) f == jump

theorem partition (cc : Code) (fs : List Flags) (f : Flags) :
    (f ∈ arm cc true fs ∨ f ∈ arm cc false fs ↔ f ∈ fs) ∧
    ¬(f ∈ arm cc true fs ∧ f ∈ arm cc false fs) := by
  simp [arm]
  grind

-- A denied store on the sequential arm is unreachable exactly when
-- all inputs take the jump. The empty set is unreachable, not a vote.
theorem skipStore (cc : Code) (fs : List Flags) (h : fs ≠ []) :
    arm cc false fs = [] ↔ answer (condition cc) fs = some true := by
  rw [unanimous]
  simp [arm, h]

-- DDI 0100I A7.1.45. For a defined copy and multiply, BNE skips
-- exactly for a nonzero *word*. A nonzero source alone is insufficient.
open ThumbMultiply in
theorem squareBranch (r : Registers) (d n : Nat) (hd : d < 8) (hn : n < 8)
    (ok : thumbOK (t1 d n) = true) (c v : Bool) :
    let result := (afterPair r d n hd hn ok d).toNat
    let f := nzcv (decide (2^31 ≤ result)) (result == 0) c v
    taken 1 f = true ↔ (r d).toNat ^ 2 % 2^32 ≠ 0 := by
  have test : ∀ a b d e, taken 1 (nzcv a b d e) = !b := by decide
  simp [test, (square r d n hd hn ok).1]

theorem wrapExample : (65536:Nat)^2 % 2^32 = 0 ∧ (65537:Nat)^2 % 2^32 ≠ 0 := by decide

end ThumbControl
