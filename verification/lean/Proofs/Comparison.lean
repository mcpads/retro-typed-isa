import Proofs.FlagTests

/-! Check the comparison selectors from condition-profiles.md against
integer order. The flags below describe subtraction. No assumption is
made that a particular prior instruction sets or preserves these flags. -/
namespace Comparison

-- Signed order uses the signed residue of a word in [0, 2*h).
def signed (h a : Int) : Int := if a < h then a else a - 2*h

-- Reduce a signed difference into [-h, h).
def wrap (h d : Int) : Int :=
  if d < -h then d + 2*h else if h ≤ d then d - 2*h else d

def difference (h a b : Int) := if a < b then a - b + 2*h else a - b

-- Subtracting the unsigned words and reinterpreting the result as signed
-- gives the wrapped signed difference. The exact difference need not fit.
theorem residue (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    signed h (difference h a b) = wrap h (signed h a - signed h b) := by
  unfold difference wrap signed
  grind

def overflow (h d : Int) : Bool := decide (d < -h ∨ h ≤ d)

theorem signed_order (h d : Int) (lo : -2*h < d) (hi : d < 2*h) :
    (decide (wrap h d < 0) != overflow h d) = decide (d < 0) := by
  simp only [overflow, wrap]
  split
  · simp [show ¬ d + 2*h < 0 by omega, show d < -h by omega, show d < 0 by omega]
  split
  · simp [show d - 2*h < 0 by omega, show h ≤ d by omega, show ¬ d < 0 by omega]
  · simp [show ¬ d < -h by omega, show ¬ h ≤ d by omega]

-- Column order is equality, inequality, four unsigned orders (<,≥,≤,>),
-- then four signed orders in the same order. The two smaller instruction
-- families below only supply the first four columns.
def row (z borrow lt : Bool) : List Bool :=
  [z, !z, borrow, !borrow, borrow || z, !(borrow || z), lt, !lt, lt || z, !(lt || z)]

def packed (p n z c v : Bool) : Nat :=
  16*p.toNat + 8*n.toNat + 4*z.toNat + 2*c.toNat + v.toNat

-- Four-bit assignment used by the V810 and TLCS-900/H guards.
def status (h a b : Int) : Nat :=
  let diff := difference h a b
  packed false (decide (signed h diff < 0)) (decide (diff = 0))
    (decide (a < b)) (overflow h (signed h a - signed h b))

def rows (r : List Bool) := [r, r, r, r, r, r.take 4, r.take 4]

def selectors (p n z borrow v : Bool) : List (List Bool) :=
  -- ARM and 6502 use the complement of borrow in the carry position.
  let x := packed p n z borrow v
  let y := packed p n z (!borrow) v
  let tests (f : Nat → Predicate.Test) (word : Nat) (codes : List Nat) :=
    codes.map fun code => f code word
  [ tests FlagTests.intel x [4,5,2,3,6,7,12,13,14,15],
    tests FlagTests.motorola x [7,6,5,4,3,2,13,12,15,14],
    tests FlagTests.v810 x [2,10,1,9,3,11,6,14,7,15],
    tests FlagTests.toshiba x [6,14,7,15,3,11,1,9,2,10],
    ([0,1,3,2,9,8,11,10,13,12] : List (Fin 15)).map (fun i => FlagTests.arm i y),
    tests FlagTests.zilog x [1,0,3,2],
    tests FlagTests.relative y [0xf0,0xd0,0x90,0xb0] ]

-- This step examines even observations that cannot result from a
-- subtraction. A change to the truth table can break it without a
-- corresponding change in the set of input flags.
set_option maxRecDepth 4096 in
set_option maxHeartbeats 6000000 in
theorem flag_orders : ∀ p n z borrow v : Bool,
    selectors p n z borrow v = rows (row z borrow (n != v)) := by decide

def order (h a b : Int) : List Bool :=
  let x := signed h a
  let y := signed h b
  [decide (a = b), decide (a ≠ b),
   decide (a < b), decide (a ≥ b), decide (a ≤ b), decide (a > b),
   decide (x < y), decide (x ≥ y), decide (x ≤ y), decide (x > y)]

-- No operand sampling. h = 2^(width - 1) is one application.
theorem agrees (h a b : Int) (p : Bool)
    (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    let diff := difference h a b
    let d := signed h a - signed h b
    selectors p (decide (signed h diff < 0)) (decide (diff = 0))
      (decide (a < b)) (overflow h d)
      = rows (order h a b) := by
  have inside (u : Int) (hu : 0 ≤ u ∧ u < 2*h) :
      -h ≤ signed h u ∧ signed h u < h := by unfold signed; split <;> omega
  have inj : signed h a = signed h b ↔ a = b := by
    unfold signed
    split <;> split <;> omega
  have ia := inside a ha
  have ib := inside b hb
  have zero : difference h a b = 0 ↔ a = b := by unfold difference; split <;> omega
  dsimp only
  rw [residue h a b ha hb, flag_orders, signed_order _ _ (by omega) (by omega)]
  apply congrArg rows
  simp [row, order, zero]
  refine ⟨?_, ?_, ?_, by omega, ?_, ?_, ?_⟩ <;>
    apply Bool.eq_iff_iff.mpr <;> simp <;> omega

end Comparison
