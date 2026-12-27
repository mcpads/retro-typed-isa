import Proofs.Literal

/-! ARM DDI 0100I A4.1.8 and A7.1.17. ARM places the lowest variable
displacement bit above the other 24. Thumb BLX requires suffix bit zero
to be clear and rounds the final sum down to an ARM word address. -/

namespace Exchange

def arm (f : BitVec 25) : BitVec 32 :=
  0b1111101#7 ++ f.extractLsb' 0 1 ++ f.extractLsb' 1 24

theorem arm_iff (f : BitVec 25) (w : BitVec 32) :
    arm f = w ↔ w.extractLsb' 25 7 = 0b1111101#7 ∧
      w.extractLsb' 0 24 ++ w.extractLsb' 24 1 = f := by
  unfold arm
  rw [Branch.pieces (p := 8) (n := 24), Branch.pieces (p := 7) (n := 1),
    Branch.pieces (p := 24) (n := 1)]
  simp (disch := decide) only [Branch.slice, Nat.reduceAdd]
  grind only

theorem arm_delta (hi : BitVec 24) (h : BitVec 1) :
    Displacement.bytes 1 (hi ++ h) = hi.toInt * 4 + (h.toNat : Int) * 2 := by
  rw [Displacement.scaled (by decide), BitVec.toInt_append]
  simp
  omega

-- Low 16 bits of the serialized word are the first halfword in memory.
def thumb (f : BitVec 21) : BitVec 32 :=
  (0b11101#5 ++ f.extractLsb' 0 10 ++ 0#1) ++ (0b11110#5 ++ f.extractLsb' 10 11)

theorem thumb_iff (f : BitVec 21) (w : BitVec 32) :
    thumb f = w ↔ w.extractLsb' 11 5 = 0b11110#5 ∧ w.extractLsb' 27 5 = 0b11101#5 ∧
      w.extractLsb' 16 1 = 0#1 ∧ w.extractLsb' 0 11 ++ w.extractLsb' 17 10 = f := by
  unfold thumb
  rw [Branch.pieces (p := 16) (n := 16), Branch.pieces (p := 15) (n := 1),
    Branch.pieces (p := 5) (n := 10), Branch.pieces (p := 5) (n := 11),
    Branch.pieces (p := 11) (n := 10)]
  simp (disch := decide) only [Branch.slice, Nat.reduceAdd]
  grind only

def thumbTarget (pc : BitVec 32) (f : BitVec 21) : Option Nat :=
  Branch.checked (Literal.aligned pc) 4 2 f

theorem thumb_target_iff (pc : BitVec 32) (f : BitVec 21) (dest : Nat) :
    thumbTarget pc f = some dest ↔
      dest < 2^32 ∧ (dest : Int) = ((pc.toNat : Int) + 4 + f.toInt * 4) / 4 * 4 := by
  rw [thumbTarget, Branch.checked_iff, Displacement.scaled (by decide)]
  have := pc.isLt
  simp only [Literal.aligned, BitVec.toNat_ofNat]
  omega

theorem thumb_aligned {pc : BitVec 32} {f : BitVec 21} {dest : Nat}
    (ok : thumbTarget pc f = some dest) : dest % 4 = 0 := by
  rw [thumb_target_iff] at ok
  omega

end Exchange
