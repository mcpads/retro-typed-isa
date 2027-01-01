import Proofs.Installation

/-! A caller supplies the logical address of the first byte of a snapshot.
A byte belongs at position i exactly when base + i is its logical address.
No subtraction in a machine integer is assumed by the specification. -/
namespace LinearOutput
open Installation

def offset (base address : Nat) : Option Nat :=
  if base ≤ address then some (address - base) else none

theorem position (base address i : Nat) :
    offset base address = some i ↔ base + i = address := by
  unfold offset
  split <;> simp <;> omega

-- On an inventory of disjoint spans it suffices to check each byte.
-- This would be false for a map that reuses a position for equal bytes.
theorem scan_linear (base : Nat) (file : Lookup) (xs : List Byte)
    (apart : (xs.map Prod.fst).Nodup) :
    scan (offset base) file [] xs ↔
      ∀ r ∈ xs, ∃ i, base + i = r.1 ∧ file i = some r.2 := by
  rw [scan_iff]
  constructor
  · intro h r hr
    obtain ⟨i, eq, _, hit⟩ := h.1 r hr
    exact ⟨i, (position ..).mp eq, hit⟩
  · intro ready
    constructor
    · intro r hr
      obtain ⟨i, eq, hit⟩ := ready r hr
      exact ⟨i, (position ..).mpr eq, by simp, hit⟩
    · rw [List.nodup_iff_pairwise_ne, List.pairwise_map] at apart ⊢
      apply List.Pairwise.imp_of_mem _ apart
      intro a b ha hb ne same
      obtain ⟨i, eq, _⟩ := ready a ha
      have atB := (position base b.1 i).mp (same ▸ (position ..).mpr eq)
      exact ne (eq.symm.trans atB)

end LinearOutput
