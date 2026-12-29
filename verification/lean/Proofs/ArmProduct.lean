import Proofs.ArmGuard

/-! DDI 0100I A4.1.34, .40, .76, .87, .128, .129 and A7.1.45.
The mathematical product and the entire incoming addend are unbounded
integers. Split a result only after reduction at the operation width. -/
namespace Arm.Product
open Arm.Predicate Arm.Guard

def number (isSigned : Bool) (x : Nat) : Int :=
  if isSigned then Comparison.signed (2^31) x else x

def total (isSigned : Bool) (a b lo hi : Nat) :=
  number isSigned a * number isSigned b + ((hi : Int) * 2^32 + lo)

def narrow (wide : Bool) (x : Int) :=
  (x % (if wide then 2^64 else 2^32)).toNat

-- Dividing into registers after addition accounts for carry out of
-- the low word, including a negative product and wrap at 2^64.
theorem halves (x : Int) (lo hi : Nat) :
    let r := narrow true (x + ((hi : Int) * 2^32 + lo))
    (r % 2^32 : Nat) = ((x % 2^32 + lo) % 2^32).toNat ∧
    r / 2^32 = ((x / 2^32 + hi + (x % 2^32 + lo) / 2^32) % 2^32).toNat := by
  simp only [narrow, if_true]
  omega

theorem sameLow (x : Int) : narrow true x % 2^32 = narrow false x := by
  simp only [narrow, if_true, Bool.false_eq_true, if_false]
  omega

-- N and Z on a long multiply depend on the full result. This is
-- the register-pair test from the operation section of the manual.
theorem longNZ (x : Int) :
    let r := narrow true x
    (2^63 ≤ r ↔ 2^31 ≤ r / 2^32) ∧
    (r = 0 ↔ r / 2^32 = 0 ∧ r % 2^32 = 0) := by
  intro r
  omega

-- C is unconstrained for pre-v5 MULS/MLAS, also V for the long forms.
-- The list represents all allowed assignments, with no chosen default.
def outcomes (v5 wide n z : Bool) (f : Flags) : List Flags :=
  let c := f.val.testBit 1
  let v := f.val.testBit 0
  if v5 then [nzcv n z c v]
  else if wide then [nzcv n z false false, nzcv n z false true,
                     nzcv n z true false, nzcv n z true true]
  else [nzcv n z false v, nzcv n z true v]

def flags (v5 wide : Bool) (value : Nat) :=
  outcomes v5 wide (decide ((if wide then 2^63 else 2^31) ≤ value)) (value == 0)

private theorem equal (a b c d e f : Bool) :
    nzcv a b c d = nzcv a b e f ↔ c = e ∧ d = f := by
  revert a b c d e f
  decide

theorem allowed (v5 wide n z c v : Bool) (f : Flags) :
    nzcv n z c v ∈ outcomes v5 wide n z f ↔
    (v5 → c = f.val.testBit 1) ∧ (v5 ∨ ¬wide → v = f.val.testBit 0) := by
  cases v5 <;> cases wide <;> simp [outcomes, equal] <;> grind

end Arm.Product
