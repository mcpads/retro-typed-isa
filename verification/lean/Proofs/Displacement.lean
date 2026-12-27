import Std

/-! A signed field followed by zero low bits represents a displacement
in bytes. Interpret the sign before widening it to the address width.
The inverse is partial even when every address is representable. -/

namespace Displacement

variable {n s a : Nat}

def bytes (s : Nat) (field : BitVec n) : Int :=
  (field ++ 0#s).toInt

theorem scaled (hn : 0 < n) (s : Nat) (field : BitVec n) :
    bytes s field = field.toInt * (2^s : Int) := by
  rw [bytes, BitVec.toInt_append, if_neg (by simp [Nat.ne_of_gt hn])]
  simp [Int.mul_comm]

theorem extended (hn : 0 < n) (h : n + s ≤ a) (field : BitVec n) :
    ((field ++ 0#s).signExtend a).toInt =
      (if field.msb then (field.toNat : Int) - 2^n else field.toNat) * 2^s := by
  rw [BitVec.toInt_signExtend_of_le h, ← bytes, scaled hn, BitVec.toInt_eq_msb_cond]
  simp

-- Discard no low bits or high sign bits when lowering a requested distance.
def encode (n s : Nat) (d : Int) : Option (BitVec n) :=
  let unit := (2^s : Int)
  let q := d / unit
  if d % unit = 0 ∧ -(2^(n-1)) ≤ q ∧ q < 2^(n-1) then
    some (BitVec.ofInt n q)
  else none

theorem encode_iff (hn : 0 < n) (field : BitVec n) (s : Nat) (d : Int) :
    encode n s d = some field ↔ bytes s field = d := by
  rw [scaled hn]
  have step : (2^s : Int) ≠ 0 := Int.ne_of_gt (Int.pow_pos (by decide))
  constructor
  · simp only [encode]
    split
    · next h =>
      intro eq
      cases Option.some.inj eq
      rw [BitVec.toInt_ofInt_eq_self hn h.2.1 h.2.2, Int.ediv_mul_cancel (Int.dvd_of_emod_eq_zero h.1)]
    · simp
  · rintro rfl
    simp only [encode, Int.mul_ediv_cancel _ step,
      Int.emod_eq_zero_of_dvd (Int.dvd_mul_left _ _), field.le_toInt,
      BitVec.toInt_lt, and_self, if_true, BitVec.ofInt_toInt]

theorem rejected (hn : 0 < n) (s : Nat) (d : Int) :
    encode n s d = none ↔ ∀ f : BitVec n, bytes s f ≠ d := by
  simp only [ne_eq, ← encode_iff hn]
  cases encode n s d <;> simp

-- Modular branch targets, including those below zero or above the last
-- address. No offset information is lost when the scaled field fits.
def wrapped (base : BitVec a) (s : Nat) (field : BitVec n) : BitVec a :=
  base + BitVec.ofInt a (bytes s field)

theorem delta (base : BitVec a) (h : n + s ≤ a) (field : BitVec n) :
    (wrapped base s field - base).toInt = bytes s field := by
  simp only [wrapped, bytes, BitVec.add_comm base, BitVec.add_sub_cancel]
  exact BitVec.toInt_signExtend_of_le h

theorem wrapped_iff (base target : BitVec a) (hn : 0 < n)
    (h : n + s ≤ a) (field : BitVec n) :
    encode n s (target - base).toInt = some field ↔ wrapped base s field = target := by
  rw [encode_iff hn, ← delta base h field, BitVec.toInt_inj]
  simp

end Displacement
