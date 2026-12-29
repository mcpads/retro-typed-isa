/-! ARM DDI 0406C.d A8.8.115 T1 and A1, ARM DDI 0100I A7.1.38
and A7.1.45. Rdm is both an input and the output. The second input
Rn is in bits 5:3 (T1) or 3:0 (A1). Only low registers occur here. -/
namespace ThumbMultiply

def t1 (d n : Nat) := 0x4340 + 8*n + d

def a1 (s : Bool) (d n m : Nat) :=
  0xe0000090 + (if s then 0x100000 else 0) + 65536*d + 256*m + n

-- LSL n,d,#0 saves the old d before the multiplication.
def copy (d n : Nat) := 8*d + n

-- The pre-v6 operand restriction, read directly from each encoding.
def thumbOK (w : Nat) := w % 8 != w / 8 % 8
def armOK (w : Nat) := w / 65536 % 16 != w % 16

theorem fields (d n : Fin 8) :
    t1 d n / 64 = 0b0100001101 ∧ t1 d n / 8 % 8 = n ∧ t1 d n % 8 = d ∧
    copy d n / 64 = 0 ∧ copy d n / 8 % 8 = d ∧ copy d n % 8 = n ∧
    a1 true d n d / 65536 % 16 = d ∧ a1 true d n d % 16 = n ∧
    a1 true d n d / 256 % 16 = d ∧ a1 false n d d / 65536 % 16 = n ∧
    a1 false n d d % 16 = d ∧ a1 false n d d / 256 % 16 = d := by
  revert d n
  decide

-- Compare Thumb with its ARM expansion and with an ARM square using
-- a fresh destination. Equal source registers alone never exclude A1.
theorem restriction (d n : Fin 8) :
    (thumbOK (t1 d n) = true ↔ d ≠ n) ∧
    thumbOK (t1 d n) = armOK (a1 true d n d) ∧
    thumbOK (t1 d n) = armOK (a1 false n d d) := by
  revert d n
  decide

-- An independent way of recognizing the eight excluded bit patterns.
theorem diagonal (p : Fin 64) :
    thumbOK (0x4340 + p.val) = false ↔ p.val % 9 = 0 := by
  revert p
  decide

abbrev Registers := Nat → BitVec 32

private def put (r : Registers) (i : Nat) (word : BitVec 32) : Registers :=
  fun j => if j = i then word else r j

-- Read the shift amount and both pairs of registers from the actual
-- halfwords. Require distinct fields before assigning a result to MUL.
def afterPair (r : Registers) (d n : Nat) (_hd : d < 8) (_hn : n < 8)
    (_ok : thumbOK (t1 d n) = true) : Registers :=
  let a := copy d n
  let b := t1 d n
  let saved := put r (a % 8) (r (a / 8 % 8) <<< (a / 64 % 32))
  put saved (b % 8) (saved (b / 8 % 8) * saved (b % 8))

-- The caller must allow n to be overwritten.
theorem square (r : Registers) (d n : Nat) (hd : d < 8) (hn : n < 8)
    (ok : thumbOK (t1 d n) = true) :
    let out := afterPair r d n hd hn ok
    (out d).toNat = (r d).toNat ^ 2 % 2^32 ∧ out n = r d ∧
      ∀ i, i ≠ d → i ≠ n → out i = r i := by
  have distinct : d ≠ n := fun h => (restriction ⟨d,hd⟩ ⟨n,hn⟩).1.mp ok (Fin.ext h)
  obtain ⟨_,src,dst,zero,fromReg,toReg,_⟩ := fields ⟨d,hd⟩ ⟨n,hn⟩
  dsimp only at src dst zero fromReg toReg
  dsimp only [afterPair]
  rw [src,dst,zero,fromReg,toReg]
  refine ⟨?_, ?_, ?_⟩
  · simp [put, distinct, BitVec.toNat_mul, Nat.pow_two]
  · simp [put, Ne.symm distinct]
  · intro i h₁ h₂
    simp [put, h₁, h₂]

end ThumbMultiply
