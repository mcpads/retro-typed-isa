import Proofs.RelativePc

/-! Near transfers retain CS. IP/EIP arithmetic is independent of the
width used to check that the source instruction can be placed. -/
namespace Segmented

variable {w n : Nat}

def base (pc : BitVec 32) (len w : Nat) : BitVec w :=
  pc.setWidth w + BitVec.ofNat w len

def near (cs : BitVec 16) (pc : BitVec 32) (len w : Nat) (f : BitVec n) : BitVec (16+w) :=
  cs ++ RelativePc.target (pc.setWidth w) len f

theorem near_iff (cs : BitVec 16) (pc : BitVec 32) (len : Nat) (f : BitVec n)
    (dest : BitVec (16+w)) (hn : 0 < n) (fits : n ≤ w) :
    near cs pc len w f = dest ↔ dest.extractLsb' w 16 = cs ∧
      Displacement.encode n 0 (dest.extractLsb' 0 w - base pc len w).toInt = some f := by
  rw [near, Branch.pieces, Displacement.wrapped_iff _ _ hn fits]
  exact and_congr eq_comm Iff.rfl

-- The source window is a placement contract of the 80386 profile.
-- It includes the very last byte and rejects a straddling instruction.
def intel (cs : BitVec 16) (pc : BitVec 32) (len code operand : Nat) (f : BitVec n) :=
  if pc.toNat + len ≤ 2^code then some (near cs pc len operand f) else none

theorem intel_iff (cs : BitVec 16) (pc : BitVec 32) (len code : Nat) (f : BitVec n)
    (dest : BitVec (16+w)) (pos : 0 < len) (hn : 0 < n) (fits : n ≤ w) :
    intel cs pc len code w f = some dest ↔
      pc.toNat + (len-1) < 2^code ∧ dest.extractLsb' w 16 = cs ∧
        Displacement.encode n 0 (dest.extractLsb' 0 w - base pc len w).toInt = some f := by
  rw [← near_iff cs pc len f dest hn fits]
  have h : pc.toNat + (len-1) < 2^code ↔ pc.toNat + len ≤ 2^code := by omega
  rw [h]
  unfold intel
  split <;> simp [*]

private theorem base_sum (pc : BitVec 32) (len w : Nat) :
    base pc len w = BitVec.ofNat w (pc.toNat + len) := by
  rw [base, BitVec.ofNat_add, BitVec.ofNat_toNat]

-- For a 66-prefixed near CALL in 16-bit code, using the code default
-- for the saved offset makes a difference exactly at the final byte.
theorem code16_save_iff (pc : BitVec 32) (len : Nat) (fits : pc.toNat + len ≤ 2^16) :
    (base pc len 16).setWidth 32 ≠ base pc len 32 ↔ pc.toNat + len = 2^16 := by
  simp only [base_sum, ne_eq, BitVec.toNat_eq, BitVec.toNat_setWidth, BitVec.toNat_ofNat]
  omega

-- A CALL with a 32-bit operand ending at the last byte of a 16-bit
-- source window saves 0x10000. A sequential edge there wraps to IP=0.
theorem code16_boundary (pc : BitVec 32) (len : Nat) (edge : pc.toNat + len = 2^16) :
    base pc len 16 = 0 ∧ base pc len 32 = 0x10000 := by
  rw [base_sum, base_sum, edge]
  decide

end Segmented
