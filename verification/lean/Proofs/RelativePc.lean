import Proofs.Branch

/-! Byte displacements. The relative base is an ISA rule. It need not
coincide with the sequential successor or the saved return address. -/
namespace RelativePc

variable {a n : Nat}

def target (pc : BitVec a) (bias : Nat) (f : BitVec n) :=
  Displacement.wrapped (pc + BitVec.ofNat a bias) 0 f

theorem recover (pc : BitVec a) (bias : Nat) (f : BitVec n)
    (hn : 0 < n) (fits : n ≤ a) :
    (target pc bias f - (pc + BitVec.ofNat a bias)).toInt = f.toInt := by
  rw [target, Displacement.delta _ fits, Displacement.scaled hn]
  simp

-- JR/DJNZ, HuC6280 branches and the Toshiba JR/JRL/CALR forms
-- place a little-endian displacement after the opcode and operands.
def little {p : Nat} (tag : BitVec p) (f : BitVec n) := f ++ tag

theorem little_iff {p : Nat} (tag : BitVec p) (f : BitVec n) (w : BitVec (n+p))
    (pc dest : BitVec a) (bias : Nat) (hn : 0 < n) (fits : n ≤ a) :
    (little tag f = w ∧ target pc bias f = dest) ↔
      w.extractLsb' 0 p = tag ∧ w.extractLsb' p n = f ∧
        Displacement.encode n 0 (dest - (pc + BitVec.ofNat a bias)).toInt = some f := by
  rw [little, Branch.pieces, Displacement.wrapped_iff _ _ hn fits, target]
  grind only

private theorem adjacent (pc : BitVec a) (k : Nat) (f : BitVec n) :
    target pc (k+1) f = target pc k f + 1 := by
  unfold target Displacement.wrapped
  rw [BitVec.ofNat_add, ← BitVec.add_assoc, BitVec.add_assoc,
    BitVec.add_comm (BitVec.ofNat a 1), ← BitVec.add_assoc]
  rfl

-- The two-byte JR, DJNZ and Bcc base and the three-byte BBR/BBS
-- base always yield different targets for the same field.
theorem byte_relative (pc : BitVec 16) (f : BitVec 8) :
    target pc 3 f = target pc 2 f + 1 ∧ target pc 3 f ≠ target pc 2 f := by
  rw [adjacent pc 2]
  exact ⟨rfl, fun h => absurd ((BitVec.add_right_eq_self).mp h) (by decide)⟩

-- Toshiba CPU900H-21, -57, -85, -166. Neither the high PC byte
-- nor the sign bit of the field is replicated in an absolute target.
def absolute16 (f : BitVec 16) : BitVec 24 := 0#8 ++ f

theorem absolute16_value (f : BitVec 16) : (absolute16 f).toNat = f.toNat := by
  change ((0#8 ++ f) : BitVec (8+16)).toNat = f.toNat
  rw [BitVec.toNat_append]
  simp

theorem absolute16_iff (tag : BitVec 8) (f : BitVec 16) (word dst : BitVec 24) :
    (little tag f = word ∧ absolute16 f = dst) ↔
      word.extractLsb' 0 8 = tag ∧ word.extractLsb' 8 16 = f ∧
      dst.extractLsb' 0 16 = f ∧ dst.extractLsb' 16 8 = 0#8 := by
  rw [little, absolute16, Branch.pieces, Branch.pieces]
  grind only

-- Toshiba CPU900H. LDAR ends one byte after the base of its relative
-- address. The selector following d16 never contributes to that address.
def ldar (pc : BitVec 24) (f : BitVec 16) := target pc 4 f

def ldarWord (wide : BitVec 1) (reg : BitVec 3) (f : BitVec 16) : BitVec 40 :=
  0b001#3 ++ wide ++ 0#1 ++ reg ++ f ++ 0x13f3#16

theorem ldar_iff (wide : BitVec 1) (reg : BitVec 3) (f : BitVec 16) (word : BitVec 40) :
    ldarWord wide reg f = word ↔
      word.extractLsb' 0 16 = 0x13f3#16 ∧ word.extractLsb' 16 16 = f ∧
      word.extractLsb' 32 3 = reg ∧ word.extractLsb' 35 1 = 0#1 ∧
      word.extractLsb' 36 1 = wide ∧ word.extractLsb' 37 3 = 0b001#3 := by
  unfold ldarWord
  rw [Branch.pieces (p := 24) (n := 16), Branch.pieces (p := 8) (n := 16),
    Branch.pieces (p := 5) (n := 3), Branch.pieces (p := 4) (n := 1),
    Branch.pieces (p := 3) (n := 1)]
  simp (disch := decide) only [Branch.slice, Nat.reduceAdd]
  grind only

theorem ldar_from_next (pc : BitVec 24) (f : BitVec 16) :
    ldar pc f + 1 = Displacement.wrapped (pc + 5) 0 f := by
  exact (adjacent pc 4 f).symm

-- Motorola MC68000. Byte zero selects an extension word. FF remains
-- the displacement -1 on this processor.
def branchField (b : BitVec 8) (ext : BitVec 16) : BitVec 16 :=
  if b = 0 then ext else b.signExtend 16

theorem branchField_signed (b : BitVec 8) (ext : BitVec 16) :
    (branchField b ext).toInt = if b = 0 then ext.toInt else b.toInt := by
  unfold branchField
  split
  · rfl
  · exact BitVec.toInt_signExtend_of_le (by decide)

def m68k (pc : BitVec 32) (b : BitVec 8) (ext : BitVec 16) :=
  target pc 2 (branchField b ext)

theorem bsr_word (pc : BitVec 32) (ext : BitVec 16) :
    (m68k pc 0 ext - (pc + 4) + 2).toInt = ext.toInt := by
  have h : m68k pc 0 ext - (pc + 4) + 2 = m68k pc 0 ext - (pc + 2) := by
    rw [BitVec.eq_sub_iff_add_eq, BitVec.add_assoc, BitVec.add_comm 2, BitVec.add_assoc pc]
    exact BitVec.sub_add_cancel _ _
  rw [h]
  exact recover pc 2 ext (by decide) (by decide)

def bus (addr : BitVec 32) := addr.setWidth 24

theorem bus_alignment (pc : BitVec 32) (b : BitVec 8) (ext : BitVec 16)
    (even : pc.toNat % 2 = 0) :
    let dest := m68k pc b ext
    (bus dest).toNat = dest.toNat % 2^24 ∧
      dest.toNat % 2 = (if b = 0 then ext.toInt else b.toInt) % (2 : Int) ∧
      (bus dest).toNat % 2 = dest.toNat % 2 := by
  dsimp only
  refine ⟨rfl, ?_, ?_⟩
  · simp [m68k, target, Displacement.wrapped, Displacement.scaled (by decide : 0 < 16),
      branchField_signed]
    omega
  · simp [bus]

end RelativePc
