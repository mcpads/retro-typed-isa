/-!
IBM Gekko User's Manual v1.2, BC, BCCTR, BCLR (pp. 12-23 to 12-28),
integer comparisons (12-29 to 12-32), condition-register Boolean operations.
https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=359
IBM 750CL User's Manual §§2.3.4.1 and 2.3.4.4.
https://fail0verflow.com/media/files/ppc_750cl.pdf#page=109

Describe BO by rows of the options table. The input to a zero test is
identified by equality to one *before* the instruction. Separately relate
this table to the pseudocode's test of the updated register. BI selects
a single condition bit. Prediction does not select a successor.
-/
namespace PowerGuards

abbrev Word := BitVec 32

inductive Count where
  | ignore | nonzero | zero
  deriving DecidableEq, Repr

def optionWord (count : Count) (expect : Option Bool) (hint : Bool) : Nat :=
  let condition := match expect with
    | none => 16
    | some false => 0
    | some true => 8
  let test := match count with
    | .ignore => 4
    | .nonzero => 0
    | .zero => 2
  condition + test + hint.toNat

def fires (count : Count) (expect : Option Bool) (bit : Bool) (before : Word) : Bool :=
  let countOK := match count with
    | .ignore => true
    | .nonzero => before != 1
    | .zero => before == 1
  countOK && expect.all (· == bit)

def after (count : Count) (before : Word) : Word :=
  if count = .ignore then before else before - 1

def boPseudocode (bo : Nat) (bit : Bool) (before : Word) : Word × Bool :=
  let next := if bo.testBit 2 then before else before - 1
  let ctrOK := bo.testBit 2 || ((next != 0) ^^ bo.testBit 1)
  let condOK := bo.testBit 4 || (bit == bo.testBit 3)
  (next, ctrOK && condOK)

theorem decremented_zero (x : Word) : x - 1 = 0 ↔ x = 1 := by
  change (x - 1#32 = 0#32 ↔ x = 1#32)
  simp [← BitVec.toNat_inj, BitVec.toNat_sub]
  omega

theorem option_rows (c : Count) (expected : Option Bool) (bit hint : Bool) (x : Word) :
    boPseudocode (optionWord c expected hint) bit x = (after c x, fires c expected bit x) := by
  have eq : (x - 1#32 == 0#32) = (x == 1#32) := by
    apply Bool.eq_iff_iff.mpr
    simp only [beq_iff_eq]
    exact decremented_zero x
  cases c <;> cases expected <;> try rename_i b; cases b
  all_goals
    cases hint <;> cases bit <;>
      simp [optionWord, boPseudocode, after, fires, bne, eq, Nat.testBit, Option.all]

theorem ignored_hint (c : Count) (expected : Option Bool) (bit : Bool) (x : Word) :
    boPseudocode (optionWord c expected true) bit x =
    boPseudocode (optionWord c expected false) bit x := by rw [option_rows, option_rows]

theorem zero_wrap : after .nonzero 0 = 0xffffffff ∧ fires .nonzero none false 0 = true := by
  decide

theorem missed_count (expected : Option Bool) (bit : Bool) (x : Word)
    (miss : expected.all (· == bit) = false) :
    after .zero x = x - 1 ∧ fires .zero expected bit x = false := by
  simp [after, fires, miss]

-- IBM numbers the CR bits from the most significant end of the word.
def field (a b : Int) (so : Bool) : Nat :=
  (if a < b then 8 else if a > b then 4 else 2) + so.toNat

def crBit (a b : Int) (so : Bool) (i : Fin 4) : Bool :=
  match i.val with
  | 0 => decide (a < b)
  | 1 => decide (a > b)
  | 2 => decide (a = b)
  | _ => so

theorem field_order (a b : Int) (so : Bool) (i : Fin 4) :
    (field a b so).testBit (3 - i.val) = crBit a b so i := by
  have hs : i = 0 ∨ i = 1 ∨ i = 2 ∨ i = 3 := by omega
  by_cases l : a < b
  · have g : ¬b < a := by omega
    have n : a ≠ b := by omega
    rcases hs with rfl | rfl | rfl | rfl <;> cases so <;> simp [field, crBit, l, g, n] <;> decide
  by_cases g : b < a
  · have n : a ≠ b := by omega
    rcases hs with rfl | rfl | rfl | rfl <;> cases so <;> simp [field, crBit, l, g, n] <;> decide
  have h : a = b := by omega
  subst b
  rcases hs with rfl | rfl | rfl | rfl <;> cases so <;> simp [field, crBit] <;> decide

def compare (signed : Bool) (x : Word) (imm : BitVec 16) : Int × Int :=
  if signed then (x.toInt, imm.toInt) else (x.toNat, imm.toNat)

-- The only store in CMP / BC +8 / STW / NOP lies on the sequential arm.
-- Failure to grant any of its four bytes denies that arm.
def permitted (taken : Bool) (grant : Nat → Bool) : Bool :=
  taken || (List.range 4).all grant

theorem protected_lane (taken : Bool) (missing : Nat) (h : missing < 4) :
    permitted taken (fun i => i != missing) = taken := by
  have n : (List.range 4).all (fun i => i != missing) = false := by
    simp [List.all_eq_false, h]
  simp [permitted, n]

end PowerGuards
