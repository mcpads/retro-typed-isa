import Proofs.MipsJump

/-! VR4300 CPU instruction details, BEQ, BEQL, J and JAL. This profile
checks that PC + 4 fits before adding a displacement. A 64-bit jump
preserves 36 high bits from that slot, including any carry into bit 32. -/

namespace MipsSlot

def branch (pc : BitVec 64) (field : BitVec 16) : Option Nat :=
  if pc.toNat + 4 < 2^64 then Branch.checked pc 4 2 field else none

theorem branch_iff (pc : BitVec 64) (f : BitVec 16) (dest : Nat) :
    branch pc f = some dest ↔
      pc.toNat + 4 < 2^64 ∧ dest < 2^64 ∧
      Displacement.encode 16 2 ((dest : Int) - pc.toNat - 4) = some f := by
  simp only [branch, Displacement.encode_iff (by decide : 0 < 16)]
  split <;> simp [*, Branch.checked_iff] <;> omega

def jump (pc : BitVec 64) (index : BitVec 26) : Option (BitVec 64) :=
  if pc.toNat + 4 < 2^64 then
    some ((pc + 4).extractLsb' 28 36 ++ index ++ 0#2)
  else none

theorem jump_iff (pc dest : BitVec 64) (index : BitVec 26) :
    jump pc index = some dest ↔
      pc.toNat + 4 < 2^64 ∧ dest.toNat / 2^28 = (pc.toNat + 4) / 2^28 ∧
      dest.toNat % 2^28 = index.toNat * 4 := by
  have join {m n : Nat} (x : BitVec m) (y : BitVec n) :
      (x ++ y).toNat = x.toNat * 2^n + y.toNat := by
    rw [BitVec.toNat_append, ← Nat.shiftLeft_add_eq_or_of_lt y.isLt, Nat.shiftLeft_eq]
  have := dest.isLt
  have := index.isLt
  simp only [jump]
  split
  · simp only [Option.some.injEq, BitVec.toNat_eq, join, BitVec.extractLsb'_toNat,
      Nat.shiftRight_eq_div_pow, BitVec.toNat_add, BitVec.toNat_ofNat,
      show (4 : BitVec 64).toNat = 4 from rfl]
    omega
  · simp [*]

theorem unique_index (pc dest : BitVec 64) (x y : BitVec 26)
    (hx : jump pc x = some dest) (hy : jump pc y = some dest) : x = y := by
  rw [jump_iff] at hx hy
  rw [BitVec.toNat_eq]
  omega

-- A representable target cannot recover a missing architectural slot.
theorem missing_slot (pc : BitVec 64) (h : 2^64 ≤ pc.toNat + 4)
    (f : BitVec 16) (i : BitVec 26) :
    branch pc f = none ∧ jump pc i = none := by
  simp [branch, jump, Nat.not_lt.mpr h]

end MipsSlot
