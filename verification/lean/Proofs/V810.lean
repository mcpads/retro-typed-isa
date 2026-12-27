import Proofs.Branch

/-! NEC U10082E. The first little-endian halfword contains the high
displacement bits. The PC base is the address of the instruction. -/
namespace V810

def short (cc : BitVec 4) (f : BitVec 8) : BitVec 16 :=
  0b100#3 ++ cc ++ f ++ 0#1

theorem short_iff (cc : BitVec 4) (f : BitVec 8) (w : BitVec 16) :
    short cc f = w ↔ w.extractLsb' 13 3 = 0b100#3 ∧ w.extractLsb' 9 4 = cc ∧
      w.extractLsb' 1 8 = f ∧ w.extractLsb' 0 1 = 0#1 := by
  unfold short
  rw [Branch.pieces (p := 15) (n := 1), Branch.pieces (p := 7) (n := 8),
    Branch.pieces (p := 3) (n := 4)]
  simp (disch := decide) only [Branch.slice, Nat.reduceAdd]
  grind only

def jump (link : BitVec 1) (f : BitVec 25) : BitVec 32 :=
  (f.extractLsb' 0 15 ++ 0#1) ++ (0b10101#5 ++ link ++ f.extractLsb' 15 10)

theorem jump_iff (link : BitVec 1) (f : BitVec 25) (word : BitVec 32) :
    jump link f = word ↔ word.extractLsb' 11 5 = 0b10101#5 ∧ word.extractLsb' 10 1 = link ∧
      word.extractLsb' 16 1 = 0#1 ∧ word.extractLsb' 0 10 ++ word.extractLsb' 17 15 = f := by
  unfold jump
  rw [Branch.pieces (p := 16) (n := 16), Branch.pieces (p := 15) (n := 1),
    Branch.pieces (p := 6) (n := 10), Branch.pieces (p := 5) (n := 1),
    Branch.pieces (p := 10) (n := 15)]
  simp (disch := decide) only [Branch.slice, Nat.reduceAdd]
  grind only

theorem jump_roundtrip (pc dest : BitVec 32) (link : BitVec 1) (f : BitVec 25)
    (w : BitVec 32) :
    (jump link f = w ∧ Displacement.wrapped pc 1 f = dest) ↔
    (w.extractLsb' 11 5 = 0b10101#5 ∧ w.extractLsb' 10 1 = link ∧
      w.extractLsb' 16 1 = 0#1 ∧ w.extractLsb' 0 10 ++ w.extractLsb' 17 15 = f) ∧
      Displacement.encode 25 1 (dest - pc).toInt = some f := by
  rw [jump_iff, Displacement.wrapped_iff pc dest (by decide) (by decide)]

end V810
