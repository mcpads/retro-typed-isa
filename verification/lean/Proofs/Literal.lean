import Proofs.Branch

/-! PC-relative pool references for SH-2, SH-4 and Thumb. SH MOV.W
uses the full halfword-aligned PC. The word-scaled forms clear bit
one before adding the displacement. ARM-state LDR has a separate
direction bit and addresses a containing word. -/

namespace Literal

def half (pc : BitVec 32) (f : BitVec 8) :=
  pc + 4 + BitVec.ofNat 32 (f.toNat * 2)

def aligned (address : BitVec 32) := BitVec.ofNat 32 (address.toNat / 4 * 4)

def word (pc : BitVec 32) (f : BitVec 8) :=
  aligned (pc + 4) + BitVec.ofNat 32 (f.toNat * 4)

theorem half_iff (pc dest : BitVec 32) (f : BitVec 8) (h : pc.toNat % 2 = 0) :
    half pc f = dest ↔
    dest.toNat % 2 = 0 ∧ (dest - (pc + 4)).toNat = f.toNat * 2 := by
  have := dest.isLt
  have := f.isLt
  simp only [half, show (4 : BitVec 32).toNat = 4 from rfl, BitVec.toNat_eq, BitVec.toNat_add, BitVec.toNat_sub, BitVec.toNat_ofNat]
  omega

theorem word_iff (pc dest : BitVec 32) (f : BitVec 8) :
    word pc f = dest ↔
    aligned dest = dest ∧ (dest - (aligned pc + 4)).toNat = f.toNat * 4 := by
  have := dest.isLt
  have := pc.isLt
  have := f.isLt
  simp only [word, aligned, show (4 : BitVec 32).toNat = 4 from rfl, BitVec.toNat_eq, BitVec.toNat_add,
    BitVec.toNat_sub, BitVec.toNat_ofNat]
  omega

-- Searching all fields at a proposed relocation cannot hide a second
-- encoding for the same target. The PC and operation are fixed here.
theorem half_unique (pc : BitVec 32) (f g : BitVec 8) (even : pc.toNat % 2 = 0)
    (eq : half pc f = half pc g) : f = g := by
  have a := ((half_iff pc (half pc g) f even).mp eq).2
  have b := ((half_iff pc (half pc g) g even).mp rfl).2
  apply BitVec.eq_of_toNat_eq
  omega

theorem word_unique (pc : BitVec 32) (f g : BitVec 8)
    (eq : word pc f = word pc g) : f = g := by
  have a := ((word_iff pc (word pc g) f).mp eq).2
  have b := ((word_iff pc (word pc g) g).mp rfl).2
  apply BitVec.eq_of_toNat_eq
  omega

def arm (pc : BitVec 32) (up : Bool) (f : BitVec 12) :=
  let base := pc + 8
  if up then base + f.zeroExtend 32 else base - f.zeroExtend 32

-- Keep U explicitly even when +0 and -0 have the same effective address.
theorem arm_inverse (pc : BitVec 32) (up : Bool) (f : BitVec 12) :
    let dest := arm pc up f
    (if up then dest - (pc + 8) else pc + 8 - dest).toNat = f.toNat := by
  have := f.isLt
  cases up <;> simp only [arm, Bool.false_eq_true, if_false, if_true, BitVec.toNat_sub,
    BitVec.toNat_add, BitVec.zeroExtend_eq_setWidth, BitVec.toNat_setWidth] <;> omega

theorem containing_word (addr : BitVec 32) :
    aligned (aligned addr) = aligned addr ∧
    (aligned addr).toNat + addr.toNat % 4 = addr.toNat ∧
    (aligned addr).toNat % 4 = 0 := by
  have := addr.isLt
  simp only [aligned, BitVec.toNat_eq, BitVec.toNat_ofNat]
  omega

end Literal
