import Proofs.Projection

/-! Characterize the union of a progression's transfers without filling
gaps. Width can exceed stride, including at the final element. -/

namespace Layout

variable (t : Layout)

def covers (b : Nat) : Prop := ∃ i, t.selected i ∧ (t.bytes i).has b

def inside (b : Nat) : Prop :=
  t.start t.first ≤ b ∧ b ≤ (t.bytes t.last).hi

theorem within_extent (b : Nat) (h : t.covers b) : t.inside b := by
  obtain ⟨i, ⟨lo, hi⟩, left, right⟩ := h
  exact ⟨Nat.le_trans (t.monotone lo) left,
    Nat.le_trans right (Nat.add_le_add_right (t.monotone hi) _)⟩

theorem residue_iff (b : Nat) (range : t.inside b) :
    t.covers b ↔ (b - t.start t.first) % t.stride < t.width := by
  let q := (b - t.start t.first) / t.stride
  let r := (b - t.start t.first) % t.stride
  have pos := t.nonempty
  have order := t.ordered
  obtain ⟨lower, upper⟩ := range
  have split : t.start t.first + q * t.stride + r = b := by
    rw [Nat.add_assoc, Nat.div_add_mod', Nat.add_sub_of_le lower]
  constructor
  · rintro ⟨i, sel, inBytes⟩
    have le := sel.1
    have start := t.start_add t.first (i - t.first)
    rw [Nat.add_sub_of_le le] at start
    have uq : i - t.first ≤ q := by
      rw [Nat.le_div_iff_mul_le t.step]
      exact (Nat.le_sub_iff_add_le lower).mpr (by rw [Nat.add_comm, ← start]; exact inBytes.1)
    have d := Nat.mul_le_mul_right t.stride uq
    have last : b ≤ t.start i + (t.width - 1) := inBytes.2
    change r < t.width
    omega
  · intro hit
    change r < t.width at hit
    have atQ := t.start_add t.first q
    by_cases inBounds : t.first + q ≤ t.last
    · exact ⟨t.first + q, ⟨Nat.le_add_right _ _, inBounds⟩, (t.byte_iff _ _).mpr ⟨r, hit, by omega⟩⟩
    · have past := t.monotone (show t.last ≤ t.first + q by omega)
      exact ⟨t.last, ⟨order, Nat.le_refl _⟩, (show t.start t.last ≤ b by omega), upper⟩

def startsAt (b : Nat) : Prop := ∃ i, t.selected i ∧ t.start i = b

theorem start_covered (b : Nat) (h : t.startsAt b) : t.covers b := by
  obtain ⟨i, sel, rfl⟩ := h
  exact ⟨i, sel, Nat.le_refl _, (t.bytes i).valid⟩

end Layout
