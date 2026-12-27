import Proofs.Frame
import Proofs.Cardinality

/-! ARM7TDMI in ARM state. ARM DDI 0100I A4 (AND, B, BX, LDR, STR)
and A5.1 (immediate operand). The two analyses have distinct entry facts. -/

namespace Arm

-- AND r2,r2,#imm with AL and S=0. Preserve all encodings of each value.
def word (field : BitVec 12) : BitVec 32 := 0xe2022#20 ++ field

def amount (field : BitVec 12) := (field.extractLsb' 8 4).toNat * 2

def mask (field : BitVec 12) :=
  ((field.extractLsb' 0 8).zeroExtend 32).rotateRight (amount field)

theorem operands (rot : BitVec 4) (imm : BitVec 8) :
    (word (rot ++ imm)).extractLsb' 0 12 = rot ++ imm ∧
    mask (rot ++ imm) = (imm.zeroExtend 32).rotateRight (2 * rot.toNat) := by
  refine ⟨BitVec.extractLsb'_append_eq_right, ?_⟩
  rw [mask, amount, BitVec.extractLsb'_append_eq_left, BitVec.extractLsb'_append_eq_right,
    Nat.mul_comm]

-- Save the incoming link, branch over one optional word store, clear LR,
-- reload from a selected slot and return. Equal-depth paths use the same
-- aligned word slots. 14 denotes the entry LR, 0 the entry r0.
def link (save write source load : Nat) : Option Nat :=
  let original := if load = save then some 14 else none
  let changed := if load = write then some source else original
  Frame.common original changed

theorem link_iff (save write source load : Nat) :
    link save write source load = some 14 ↔
      load = save ∧ (load ≠ write ∨ source = 14) := by
  rw [link, Frame.common_iff]
  split <;> split <;> simp_all

-- Two aligned, valid word slots overlap exactly when their offsets agree.
theorem word_slots (depth a b : Nat) (ha : 4*a + 4 ≤ depth) (hb : 4*b + 4 ≤ depth) :
    let left : Frame.Slot := ⟨depth - 4*a, 4, by decide, by omega⟩
    let right : Frame.Slot := ⟨depth - 4*b, 4, by decide, by omega⟩
    (¬∃ byte, left.has byte ∧ right.has byte) ↔ a ≠ b := by
  dsimp only
  rw [← Frame.keep_iff]
  dsimp only
  omega

end Arm
