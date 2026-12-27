import Proofs.Transfers

/-! An independent byte view of a wrapping operand. For split transfers
the original page, bank or address space is preserved. -/
namespace Lanes

def byteAt (period start i : Nat) := start / period * period + (start + i) % period

theorem two_parts (period start i : Nat) (hi : i < period) :
    let room := period - start % period
    byteAt period start i =
      if i < room then start + i else start / period * period + (i - room) := by
  have pos : 0 < period := by omega
  have lt := Nat.mod_lt start pos
  have sum := Nat.mod_add_div start period
  rw [Nat.mul_comm] at sum
  dsimp [byteAt]
  rw [Nat.add_mod, Nat.mod_eq_of_lt hi]
  split
  · rw [Nat.mod_eq_of_lt (by omega)]
    omega
  · rw [Nat.mod_eq_sub_mod (by omega), Nat.mod_eq_of_lt (by omega)]
    omega

theorem unique (period start i j : Nat) (hi : i < period) (hj : j < period) :
    byteAt period start i = byteAt period start j ↔ i = j := by
  rw [two_parts _ _ _ hi, two_parts _ _ _ hj]
  have sum := Nat.mod_add_div start period
  rw [Nat.mul_comm] at sum
  have := Nat.mod_lt start (show 0 < period by omega)
  split <;> split <;> omega

-- Four equal-sized lanes. Through and from both contain the complete
-- addressed lane. Their intersection contains no other byte.
def merge (block unit lane : Nat) (left : Bool) :=
  if left then (block, block + (lane + 1) * unit)
  else (block + lane * unit, block + 4 * unit)

def has (r : Nat × Nat) (x : Nat) := r.1 ≤ x ∧ x < r.2

theorem lanes (base unit i b : Nat) (hi : i < 4) :
    let l := has (merge base unit i true) b
    let r := has (merge base unit i false) b
    ((l ∨ r) ↔ base ≤ b ∧ b < base + 4 * unit) ∧
    ((l ∧ r) ↔ base + i * unit ≤ b ∧ b < base + i * unit + unit) := by
  have := Nat.mul_le_mul_right unit hi
  simp [merge, has, Nat.succ_mul] at *
  omega

-- The byte view of a sparse peripheral transfer has neither duplicate
-- lanes nor any intervening byte.
theorem movep (start x n : Nat) :
    (∃ i < n, x = start + 2 * i) ↔
    start ≤ x ∧ x < start + 2 * n ∧ (x - start) % 2 = 0 := by
  constructor
  · rintro ⟨i, hi, rfl⟩; omega
  · intro h; exact ⟨(x - start) / 2, by omega, by omega⟩

-- A predecrement byte transfer to A7 leaves one unused byte. The
-- subsequent postincrement restores the old SP even on a 32-bit wrap.
theorem a7 (base : BitVec 32) :
    base - 2 + 2 = base ∧ base - 2 ≠ base - 1 := by
  exact ⟨BitVec.sub_add_cancel _ _, fun h => (by decide : (2 : BitVec 32) ≠ 1)
    ((BitVec.sub_right_inj base).mp h)⟩

end Lanes
