import Proofs.Comparison

/-! Compare the consequences of the arithmetic specifications with the
branch selector tables. See verification/compare-flags.md for sources. -/
namespace CompareFlags

open Comparison

-- CMP, CPX and CPY leave V untouched. A negative result is a property
-- of the reduced difference, even when the signed subtraction overflows.
def mos (h a b : Int) (v : Bool) :=
  packed false (decide (signed h (difference h a b) < 0))
    (decide (difference h a b = 0)) (decide (b ≤ a)) v

-- Express the same observations via the full-precision difference.
-- For example $7F - $FF still has N set, and $00 - $FF has N clear.
theorem mos_result (h a b : Int) (v : Bool)
    (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    let d := a - b
    mos h a b v =
      packed false (decide (-h ≤ d ∧ d < 0 ∨ h ≤ d))
        (decide (a = b)) (decide (0 ≤ d)) v := by
  have neg : signed h (difference h a b) < 0 ↔
      (-h ≤ a - b ∧ a - b < 0 ∨ h ≤ a - b) := by
    unfold signed difference
    grind
  have zero : difference h a b = 0 ↔ a = b := by
    unfold difference
    split <;> omega
  simp [mos, neg, zero, Int.sub_nonneg]

def branches := [0x10, 0x30, 0x50, 0x70, 0x90, 0xb0, 0xd0, 0xf0]

theorem mos_branches : ∀ n z c v : Bool,
    (branches.map fun op => FlagTests.relative op (packed false n z c v)) =
      [!n, n, !v, v, !c, c, !z, z] := by decide

-- SH-1/SH-2 §6, SH-4 §9. Distinguish signed GE/GT from HS/HI,
-- including equal operands and opposite signs.
theorem signed_order (x y : Int)
    (hx : 0 ≤ x ∧ x < 4294967296) (hy : 0 ≤ y ∧ y < 4294967296) :
    let h := 2147483648
    (signed h x ≥ signed h y ↔ (x < h ∧ h ≤ y) ∨ ((x < h ↔ y < h) ∧ x ≥ y)) ∧
    (signed h x > signed h y ↔ (x < h ∧ h ≤ y) ∨ ((x < h ↔ y < h) ∧ x > y)) := by
  dsimp [signed]
  grind

-- CMP/STR compares bytes in the same position. Compare with the
-- equivalent zero-byte test of the manual's XOR pseudocode.
def matchingByte (x y : BitVec 32) : Bool :=
  x.extractLsb' 0 8 == y.extractLsb' 0 8 ||
  x.extractLsb' 8 8 == y.extractLsb' 8 8 ||
  x.extractLsb' 16 8 == y.extractLsb' 16 8 ||
  x.extractLsb' 24 8 == y.extractLsb' 24 8

theorem same_lane (x y : BitVec 32) :
    let d := x ^^^ y
    matchingByte x y =
      (d.extractLsb' 0 8 == 0 || d.extractLsb' 8 8 == 0 ||
       d.extractLsb' 16 8 == 0 || d.extractLsb' 24 8 == 0) := by
  apply Bool.eq_iff_iff.mpr
  simp [matchingByte, BitVec.extractLsb'_xor, BitVec.xor_eq_zero_iff]

-- Rn = R0, Rm = R1. Use the low byte of R1 as the immediate field.
def superH (x y : Nat) : List (Nat × Bool) :=
  let sx := signed 2147483648 x
  let sy := signed 2147483648 y
  let i := y % 256
  [(0x3010, x == y), (0x3013, decide (sx ≥ sy)), (0x3017, decide (sx > sy)),
   (0x3016, decide (x > y)), (0x3012, decide (x ≥ y)),
   (0x4015, decide (sx > 0)), (0x4011, decide (sx ≥ 0)),
   (0x201c, matchingByte (BitVec.ofNat 32 x) (BitVec.ofNat 32 y)),
   (0x8800 + i, sx == signed 128 i),
   (0x2018, x &&& y == 0), (0xc800 + i, x &&& i == 0),
   (0x0018, true), (0x0008, false)]

-- SH-4 BT/S and BF/S sample T before executing the slot. Either
-- result delivers the slot's replacement T to the next instruction.
def delayed (op : Nat) (before after : Bool) :=
  (FlagTests.superH op before.toNat, after)

theorem sh_branches : ∀ t slot : Bool,
    (FlagTests.superH 0x89 t.toNat, FlagTests.superH 0x8b t.toNat) = (t, !t) ∧
    delayed 0x8d t slot = (t, slot) ∧ delayed 0x8f t slot = (!t, slot) := by decide

end CompareFlags
