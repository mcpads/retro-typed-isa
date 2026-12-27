import Std

/-! A masked 32-bit selector can only match a word if its top six
bits match. For any well-formed mask this condition is also sufficient
for *some* suffix to match. Operand validity remains a separate check. -/

namespace Primary

def admits (op : BitVec 6) (mask value : BitVec 32) : Prop :=
  op &&& mask.extractLsb' 26 6 = value.extractLsb' 26 6

theorem necessary {word mask value : BitVec 32} (h : word &&& mask = value) :
    admits (word.extractLsb' 26 6) mask value := by
  rw [admits, ← BitVec.extractLsb'_and, h]

theorem witness (op : BitVec 6) (mask value : BitVec 32) (valid : value &&& mask = value) :
    admits op mask value ↔ ((op ++ value.extractLsb' 0 26) &&& mask) = value := by
  constructor
  · intro h
    have hi := show op &&& mask.extractLsb' 26 6 = value.extractLsb' 26 6 from h
    have lo : value.extractLsb' 0 26 &&& mask.extractLsb' 0 26 = value.extractLsb' 0 26 := by
      rw [← BitVec.extractLsb'_and, valid]
    have join : mask.extractLsb' 26 6 ++ mask.extractLsb' 0 26 = mask :=
      BitVec.extractLsb'_append_extractLsb'
    conv => lhs; rhs; rw [← join]
    rw [BitVec.and_append, hi, lo]
    exact BitVec.extractLsb'_append_extractLsb'
  · intro h
    have hi := necessary h
    rw [show (op ++ value.extractLsb' 0 26).extractLsb' 26 6 = op from
      BitVec.extractLsb'_append_eq_left] at hi
    exact hi

end Primary
