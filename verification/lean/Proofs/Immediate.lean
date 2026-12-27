import Proofs.Cardinality

/-! The common immediate AND formats, using the bit positions in MIPS32
Vol. II-A rev. 3, ANDI, and SH-1/SH-2 Appendix A and SH-4 §7, AND #imm,R0.
The input to the value theorem is unrestricted. It does not describe MIPS
register zero as a source or authorize a write to register zero. -/

namespace Immediate

def andi (rs rt : BitVec 5) (imm : BitVec 16) : BitVec 32 :=
  0b001100#6 ++ rs ++ rt ++ imm

theorem andi_fields (rs rt : BitVec 5) (imm : BitVec 16) :
    let w := andi rs rt imm
    w.extractLsb' 26 6 = 0b001100#6 ∧ w.extractLsb' 21 5 = rs ∧
    w.extractLsb' 16 5 = rt ∧ w.extractLsb' 0 16 = imm := by
  dsimp [andi]
  bv_decide

theorem andi_inverse (w : BitVec 32) (op : w.extractLsb' 26 6 = 0b001100#6) :
    andi (w.extractLsb' 21 5) (w.extractLsb' 16 5) (w.extractLsb' 0 16) = w := by
  rw [andi, ← op, BitVec.extractLsb'_append_extractLsb'_eq_extractLsb' (by decide),
    BitVec.extractLsb'_append_extractLsb'_eq_extractLsb' (by decide)]
  exact BitVec.extractLsb'_append_extractLsb' (w := 16) (len := 16) (x := w)

def shAnd (imm : BitVec 8) : BitVec 16 := 0b11001001#8 ++ imm

theorem sh_fields (imm : BitVec 8) :
    (shAnd imm).extractLsb' 8 8 = 0b11001001#8 ∧ (shAnd imm).extractLsb' 0 8 = imm :=
  ⟨BitVec.extractLsb'_append_eq_left, BitVec.extractLsb'_append_eq_right⟩

theorem sh_inverse (w : BitVec 16) (op : w.extractLsb' 8 8 = 0b11001001#8) :
    shAnd (w.extractLsb' 0 8) = w := by
  rw [shAnd, ← op]
  exact BitVec.extractLsb'_append_extractLsb' (w := 8) (len := 8) (x := w)

def outputs {w : Nat} (limit : Nat) (imm : BitVec w) :=
  Mask.bounded limit (imm.zeroExtend 32)

theorem outputs_iff {w : Nat} {limit : Nat} {imm : BitVec w} {xs : List Nat}
    (h : outputs limit imm = some xs) (y : BitVec 32) :
    y.toNat ∈ xs ↔ ∃ x : BitVec 32, x &&& imm.zeroExtend 32 = y := by
  unfold outputs Mask.bounded at h
  split at h
  · cases h
    rw [Mask.exact_values, Mask.mask_image, ← BitVec.toNat_and, BitVec.toNat_inj]
  · contradiction

end Immediate
