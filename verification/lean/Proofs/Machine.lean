import Proofs.Arithmetic
import Proofs.Shared

/-! Connect the abstract intersection search to 32-bit inputs. Every
positive prefix considered in the projected run fits the floor-sum bounds.
A returned address fits the final u32 conversion. -/

namespace Layout

def machine (t : Layout) : Prop :=
  t.last < 2^32 ∧ t.stride < 2^32 ∧ (t.bytes t.last).hi < 2^32

theorem prefix_safe {t u : Layout} (ht : t.machine) (hu : u.machine)
    {r : Span} (win : t.window u = some r) (n : Nat)
    (positive : 0 < n) (length : n ≤ r.hi - r.lo + 1)
    (miss : u.width ≤ (t.start r.lo - u.start u.first) % u.stride) :
    let b := t.start r.lo - u.start u.first
    let shifted := b + u.stride - u.width
    b + u.stride < 2^128 ∧ u.width ≤ b + u.stride ∧
      Floor.safeLoop n u.stride t.stride b 0 ∧
      Floor.safeLoop n u.stride t.stride shifted 0 ∧
      Floor.floorSum n u.stride t.stride b ≤ Floor.floorSum n u.stride t.stride shifted := by
  have inside (i : Nat) (h : r.has i) := (t.starts_iff _ _ i).mp
    (show ∃ s, t.window u = some s ∧ s.has i from ⟨r, win, h⟩)
  have last := (inside r.hi ⟨r.valid, Nat.le_refl _⟩).1.2
  have bound := (inside r.lo ⟨Nat.le_refl _, r.valid⟩).2.2
  have width := Nat.le_trans miss (Nat.le_of_lt (Nat.mod_lt _ u.step))
  obtain ⟨count, step, _⟩ := ht
  obtain ⟨_, period, high⟩ := hu
  dsimp only
  refine ⟨by omega, by omega, Floor.safe ?_, Floor.safe ?_, ?_⟩
  · exact ⟨positive, u.step, by omega, by omega, by omega, by omega⟩
  · exact ⟨positive, u.step, by omega, by omega, by omega, by omega⟩
  · rw [Floor.missed _ _ _ _ u.nonempty width]
    exact Nat.le_add_right _ _

theorem result_fits {t u : Layout} (ht : t.machine) {b : Nat}
    (found : t.firstSharedByte u = some b) : b < 2^32 := by
  have h := t.shared_byte u
  rw [found] at h
  exact Nat.lt_of_le_of_lt (t.within_extent _ h.1.1).2 ht.2.2

end Layout
