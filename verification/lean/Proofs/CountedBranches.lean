import Proofs.PartialFlags

/-! Read the new byte (Zilog DJNZ) or the new word (Motorola DBcc)
against the architectural exit value. The equivalences justify a test
on the old register while keeping its new value on that same edge. -/
namespace CountedBranches

def djnz (b : Nat) : Bool × Nat :=
  let next := (b + 255) % 256
  (decide (next ≠ 0), next)

def dbcc (pass : Bool) (d : Nat) : Bool × Nat :=
  if pass then (false, d)
  else
    let next := (d + 65535) % 65536
    (decide (next ≠ 65535), d / 65536 * 65536 + next)

theorem byte (b : Nat) (h : b < 256) :
    ((djnz b).1 = true ↔ b ≠ 1) ∧
    (djnz b).2 = (if b = 0 then 255 else b - 1) := by
  simp only [djnz, decide_eq_true_eq]
  split <;> omega

theorem word (p : Bool) (d : Nat) :
    ((dbcc p d).1 = true ↔ p = false ∧ d % 65536 ≠ 0) ∧
    (dbcc p d).2 / 65536 = d / 65536 ∧
    (dbcc p d).2 % 65536 =
      (if p then d % 65536 else if d % 65536 = 0 then 65535 else d % 65536 - 1) := by
  cases p
  · simp only [dbcc, Bool.false_eq_true, if_false, decide_eq_true_eq, true_and]
    split <;> omega
  · simp [dbcc]

-- A loop revisiting a branch with the same flags can take both edges.
-- Filtering only by the common flags and then joining the counters would
-- also send the wrong counter to each destination.
def outputs (step : Nat → Bool × Nat) (inputs : List Nat) (edge : Bool) :=
  (inputs.map step).filterMap fun p => if p.1 == edge then some p.2 else none

theorem precise (step : Nat → Bool × Nat) (inputs : List Nat) (edge : Bool) (n : Nat) :
    n ∈ outputs step inputs edge ↔ ∃ i ∈ inputs, step i = (edge,n) := by
  simp [outputs, List.mem_filterMap, Prod.ext_iff]

end CountedBranches
