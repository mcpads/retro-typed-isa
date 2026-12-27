import Proofs.Layout

/-! Combine layout validity, checked arithmetic and the first bad start.
Invalid arguments take priority over overflow, then misalignment. -/

namespace Layout

inductive Result where
  | invalid
  | overflow
  | misaligned (address : Nat)
  | extent (lo hi : Nat)
  deriving Repr, DecidableEq

def validate (t : Layout) (limit a : Nat) : Result :=
  if a = 0 ∨ a &&& (a - 1) ≠ 0 then .invalid
  else if limit ≤ (t.bytes t.last).hi then .overflow
  else match t.unaligned a with
    | some i => .misaligned (t.start i)
    | none => .extent (t.start t.first) (t.bytes t.last).hi

theorem validate_iff (t : Layout) (limit a : Nat) :
    t.validate limit a = .extent (t.start t.first) (t.bytes t.last).hi ↔
      a.isPowerOfTwo ∧ ∀ i, t.selected i →
        a ∣ t.start i ∧ ∀ j, j < t.width → t.start i + j < limit := by
  have fits : (t.bytes t.last).hi < limit ↔
      ∀ i, t.selected i → ∀ j, j < t.width → t.start i + j < limit := by
    constructor
    · exact fun h i sel => ((t.fits_iff limit).mp h i sel).2.2
    · have := t.nonempty
      exact fun all => all t.last ⟨t.ordered, Nat.le_refl _⟩ (t.width - 1) (by omega)
  have good := t.first_unaligned a
  have align : t.unaligned a = none ↔ ∀ i, t.selected i → a ∣ t.start i := by
    cases h : t.unaligned a <;> rw [h] at good
    · simp [First] at good
      exact iff_of_true rfl good
    · exact iff_of_false (by simp) (fun all => good.1.2 (all _ good.1.1))
  have all : (∀ i, t.selected i → a ∣ t.start i ∧
      ∀ j, j < t.width → t.start i + j < limit) ↔
      t.unaligned a = none ∧ (t.bytes t.last).hi < limit := by
    rw [fits, align]
    exact ⟨fun f => ⟨fun i h => (f i h).1, fun i h => (f i h).2⟩,
      fun h i sel => ⟨h.1 i sel, h.2 i sel⟩⟩
  rw [all, ← Nat.ne_zero_and_sub_one_eq_zero_iff_isPowerOfTwo, validate]
  split
  · grind only
  · split
    · grind only
    · cases t.unaligned a <;> simp_all

end Layout
