import Proofs.CallStorage

/-! Physical separation of an absolute operand after checking its bus
address and logical permission. The caller supplies a stable mapping.
The forbidden list includes code, private stack and the incoming record.
For stores it also includes every protected byte. -/
namespace LeafAccess
open CallStorage StackStorage

def checkBytes (m : Mapping) (start : Int) (width : Nat) (forbidden : List Int) : Bool :=
  let data := up start width
  (data.map m).all Option.isSome && separate m data forbidden

theorem checkBytes_iff (m : Mapping) (start : Int) (width : Nat) (forbidden : List Int) :
    checkBytes m start width forbidden = true ↔
      ∀ a, start ≤ a → a < start + width →
        ∃ key, m a = some key ∧ ∀ b ∈ forbidden, m b ≠ some key := by
  simp only [checkBytes, Bool.and_eq_true, List.all_map, List.all_eq_true,
    Function.comp_apply, Option.isSome_iff_exists, separate_iff, mem_up, incoming_range]
  constructor
  · rintro ⟨mapped, free⟩ a lo hi
    obtain ⟨key, eq⟩ := mapped a ⟨lo,hi⟩
    exact ⟨key, eq, fun b hb same => free a ⟨lo,hi⟩ b hb (eq.trans same.symm)⟩
  · intro ok
    constructor
    · rintro a ⟨lo,hi⟩
      obtain ⟨key, eq, _⟩ := ok a lo hi
      exact ⟨key, eq⟩
    · rintro a ⟨lo,hi⟩ b hb same
      obtain ⟨_, eq, free⟩ := ok a lo hi
      exact free b hb (same.symm.trans eq)

end LeafAccess
