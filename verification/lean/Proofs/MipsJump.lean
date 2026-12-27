import Proofs.Branch

/-! IDT R30xx Appendix A and MIPS32 Vol. II, BEQ, J and JAL.
Both reference the address of the delay slot. Only the jump forms
copy the high four bits from that address. -/

namespace MipsJump

def beq (rs rt : BitVec 5) (f : BitVec 16) : BitVec 32 :=
  (0b000100#6 ++ rs ++ rt) ++ f

theorem beq_fields (rs rt : BitVec 5) (f : BitVec 16) :
    let w := beq rs rt f
    w.extractLsb' 26 6 = 0b000100#6 ∧ w.extractLsb' 21 5 = rs ∧
    w.extractLsb' 16 5 = rt ∧ w.extractLsb' 0 16 = f := by
  dsimp [beq]
  bv_decide

theorem beq_roundtrip (pc target : BitVec 32) (f : BitVec 16) :
    Displacement.encode 16 2 (target - (pc + 4)).toInt = some f ↔
    Displacement.wrapped (pc + 4) 2 f = target :=
  Displacement.wrapped_iff _ _ (by decide) (by decide) _

def target (pc : BitVec 32) (index : BitVec 26) : BitVec 32 :=
  (pc + 4).extractLsb' 28 4 ++ index ++ 0#2

def reachable (pc dest : BitVec 32) : Prop :=
  dest.extractLsb' 0 2 = 0#2 ∧
  dest.extractLsb' 28 4 = (pc + 4).extractLsb' 28 4

theorem target_iff (pc dest : BitVec 32) (index : BitVec 26) :
    target pc index = dest ↔
    reachable pc dest ∧ dest.extractLsb' 2 26 = index := by
  have join {m n : Nat} (x : BitVec m) (y : BitVec n) :
      (x ++ y).toNat = x.toNat * 2^n + y.toNat := by
    rw [BitVec.toNat_append, ← Nat.shiftLeft_add_eq_or_of_lt y.isLt, Nat.shiftLeft_eq]
  have := dest.isLt
  have := index.isLt
  simp only [target, reachable, BitVec.toNat_eq, join, BitVec.extractLsb'_toNat,
    Nat.shiftRight_eq_div_pow, BitVec.toNat_ofNat]
  omega

theorem has_index (pc dest : BitVec 32) :
    (∃ i, target pc i = dest) ↔ reachable pc dest := by
  simp only [target_iff]
  exact ⟨fun ⟨_, h, _⟩ => h, fun h => ⟨_, h, rfl⟩⟩

-- The last instruction of any 256 MiB region selects the next one,
-- including the wrap from the final region to region zero.
theorem last_word (region : BitVec 4) (index : BitVec 26) :
    target (region ++ 0xffffffc#28) index = (region + 1) ++ index ++ 0#2 := by
  have h : ((region ++ 0xffffffc#28) + 4).extractLsb' 28 4 = region + 1 := by
    rw [BitVec.toNat_eq, BitVec.extractLsb'_toNat, Nat.shiftRight_eq_div_pow,
      BitVec.toNat_add, BitVec.toNat_add, BitVec.toNat_append,
      ← Nat.shiftLeft_add_eq_or_of_lt (by decide), Nat.shiftLeft_eq]
    simp only [BitVec.toNat_ofNat, show (4 : BitVec 32).toNat = 4 from rfl,
      show (1 : BitVec 4).toNat = 1 from rfl]
    omega
  rw [target, h]

end MipsJump
