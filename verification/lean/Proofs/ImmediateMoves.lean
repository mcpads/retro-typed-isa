import Proofs.RegisterFacts

/-! M68000PRM pp. 4-116 to 4-120. An immediate MOVE replaces a low
field of Dn. MOVEA replaces the whole An, even for an extended word.
https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=220

The question is whether the original 32 bits survive for every input.
No assumption about the particular entry value is allowed. -/
namespace ImmediateMoves

open RegisterFacts

-- `value` is the payload after any required sign extension.
def result (radix value : Nat) (restored : Bool) (old : Nat) : Nat :=
  if restored then old else replace radix old value

def preserves (radix value : Nat) (restored : Bool) : Bool :=
  result radix value restored 0 == 0 && result radix value restored 1 == 1

-- Any nonempty constant field collapses these two distinct inputs.
-- A full save and matching restore instead return each original word.
theorem witnesses (radix value : Nat) (restored : Bool) (width : 1 < radix) :
    preserves radix value restored = true ↔
      ∀ old : Nat, old < 2^32 → result radix value restored old = old := by
  constructor
  · intro ok
    cases restored
    · have same := reconstruct 0 1 value radix
        (by rw [Nat.div_eq_of_lt (show 0 < radix by omega), Nat.div_eq_of_lt width])
      simp only [preserves, result, Bool.false_eq_true, ↓reduceIte, Bool.and_eq_true,
        beq_iff_eq] at ok
      omega
    · simp [result]
  · intro h
    simp [preserves, h 0 (by decide), h 1 (by decide)]

end ImmediateMoves
