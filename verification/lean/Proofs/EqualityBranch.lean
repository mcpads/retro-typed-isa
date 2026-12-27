import Proofs.FlagTests

/-! BEQ, BNE and their likely variants. Equality and inequality are
both possible for distinct register names, even when one is zero. -/
namespace EqualityBranch

def outcomes (opcode : Nat) (s t : Fin 32) : List Bool :=
  (if s == t then [1] else [1, 0]).map (FlagTests.mips opcode)

-- The all-zero register file witnesses equality. The register numbers
-- themselves witness inequality, preserving the architectural zero.
theorem possible (opcode bound : Nat) (s t : Fin 32) (enough : 32 ≤ bound) (taken : Bool) :
    taken ∈ outcomes opcode s t ↔
      ∃ r : Fin 32 → Nat, r 0 = 0 ∧ (∀ i, r i < bound) ∧
        taken = ((r s == r t) != opcode.testBit 0) := by
  have positive := Nat.lt_of_lt_of_le (by decide : 0 < 32) enough
  by_cases same : s = t
  · subst t
    simp [outcomes, FlagTests.mips]
    constructor
    · intro h
      exact ⟨fun _ => 0, rfl, fun _ => positive, h⟩
    · rintro ⟨_, _, _, h⟩; exact h
  · simp [outcomes, FlagTests.mips, same]
    constructor
    · rintro (h|h)
      · exact ⟨fun _ => 0, rfl, fun _ => positive, by simpa using h⟩
      · have diff : s.val ≠ t.val := fun e => same (Fin.ext e)
        exact ⟨Fin.val, rfl, fun i => Nat.lt_of_lt_of_le i.isLt enough,
          by simpa [beq_eq_false_iff_ne.mpr diff] using h⟩
    · rintro ⟨r, _, _, h⟩
      by_cases eq : r s = r t
      · left; simpa [eq] using h
      · right; simpa [beq_eq_false_iff_ne.mpr eq] using h

-- The likely forms (opcodes 20,21) annul the slot on a false outcome.
def slots (opcode : Nat) (s t : Fin 32) :=
  (outcomes opcode s t).map fun taken => !opcode.testBit 4 || taken

theorem slot_iff (opcode : Nat) (s t : Fin 32) (executed : Bool) :
    executed ∈ slots opcode s t ↔
      ∃ taken ∈ outcomes opcode s t, executed = (!opcode.testBit 4 || taken) := by
  simp [slots, eq_comm]

end EqualityBranch
