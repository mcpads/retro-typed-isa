/-! Incoming W65C816 M/X widths label every byte of its instruction.
A maximal run begins at byte zero or exactly where this label changes.
Original bytes cover a prefix of the program in a growing image. -/
namespace WidthRuns

def boundary (mode : Nat → Nat) (i : Nat) := i = 0 ∨ mode (i-1) ≠ mode i

theorem maximal (mode : Nat → Nat) (a b : Nat) :
    (∀ i, a < i → i ≤ b → ¬boundary mode i) ↔
    ∀ i, a ≤ i → i ≤ b → mode i = mode a := by
  constructor
  · intro no i
    induction i with
    | zero =>
      intro lo _
      have : a = 0 := by omega
      simp [this]
    | succ i ih =>
      intro lo hi
      by_cases eq : i+1=a
      · rw [eq]
      have same : mode i = mode (i+1) := by
        apply Classical.byContradiction
        intro ne
        exact no (i+1) (by omega) hi (.inr ne)
      exact same.symm.trans (ih (by omega) (by omega))
  · intro constant i lo hi h
    rcases h with eq | diff
    · omega
    · exact diff ((constant _ (by omega) (by omega)).trans (constant _ (by omega) hi).symm)

theorem original (a b count i : Nat) :
    min a count ≤ i ∧ i < min b count ↔ a ≤ i ∧ i < b ∧ i < count := by omega

-- The registry may already contain a later run. No prefix becomes
-- visible before all proposed IDs have been checked.
def commit (existing staged : List Nat) :=
  if staged.any (fun i => existing.contains i) then (false,existing)
  else (true,existing ++ staged)

theorem atomic (existing staged : List Nat) :
    (commit existing staged = (false,existing) ∧ ∃ i ∈ staged, i ∈ existing) ∨
    (commit existing staged = (true,existing ++ staged) ∧ ∀ i ∈ staged, i ∉ existing) := by
  unfold commit
  split
  next h => exact .inl ⟨rfl,by simpa using h⟩
  next h => exact .inr ⟨rfl,by simpa using h⟩

end WidthRuns
