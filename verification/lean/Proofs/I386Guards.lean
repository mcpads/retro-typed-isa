import Proofs.Comparison
import Proofs.I386Operands

/-! Intel 80386 Programmer's Reference Manual, §§3.2 and 3.5.2,
LOOP, SETcc, Appendices C and D.
https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=419
https://www.scs.stanford.edu/05au-cs240c/lab/i386/s03_05.htm

Flags use the observation order of FlagTests. CMP compares the signed
and unsigned interpretations of the same words. The counter is selected
by the address attribute. It is independent of the operand and stack sizes.
-/
namespace I386Guards
open I386Operands (Size)
open Comparison

def evenByte (n : Nat) : Bool :=
  (List.range 8).countP (fun bit => (n % 256).testBit bit) % 2 == 0

theorem parity_low (n : Nat) : evenByte (n % 256) = evenByte n := by
  simp [evenByte]

def cmp (h a b : Int) : Nat :=
  let diff := difference h a b
  packed (evenByte diff.toNat) (decide (signed h diff < 0))
    (decide (diff = 0)) (decide (a < b)) (overflow h (signed h a - signed h b))

-- The first row of the independent selector theorem specializes to
-- x86 CMP. It relates ten flag tests to ordinary integer comparisons.
theorem cmp_order (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    ([4,5,2,3,6,7,12,13,14,15] : List Nat).map (fun cc => FlagTests.intel cc (cmp h a b)) =
      order h a b := by
  have proof := agrees h a b (evenByte (difference h a b).toNat) ha hb
  exact (List.cons.inj proof).1

-- Relate the sixteen fields to the eight pairs in Table 3-2, including
-- non-arithmetic flag inputs and the two independent disjuncts for JLE.
def table (p s z c o : Bool) : List Bool :=
  [o,!o,c,!c,z,!z,c || z,!c && !z,s,!s,p,!p,s != o,s == o,
   z || (s != o), !z && (s == o)]

set_option maxRecDepth 4096 in
set_option maxHeartbeats 4000000 in
theorem all_fields : ∀ p s z c o : Bool,
    (List.range 16).map (fun cc => FlagTests.intel cc (packed p s z c o)) =
      table p s z c o := by decide

inductive Branch where
  | loopne | loope | loop | jcxz
  deriving DecidableEq

def after (op : Branch) (q n : Nat) : Nat :=
  if op = .jcxz then n else n - n%q + ((n%q + q - 1)%q)

def take (op : Branch) (q n : Nat) (z : Bool) : Bool :=
  match op with
  | .jcxz => n%q == 0
  | .loop => n%q != 1
  | .loope => n%q != 1 && z
  | .loopne => n%q != 1 && !z

private theorem step (q n : Nat) (hq : 1 < q) :
    (n%q + q - 1)%q = if n%q = 0 then q - 1 else n%q - 1 := by
  have h := Nat.mod_lt n (by omega : 0 < q)
  split
  · rw [show n%q + q - 1 = q - 1 by omega, Nat.mod_eq_of_lt (by omega)]
  · rw [show n%q + q - 1 = (n%q - 1) + q by omega, Nat.add_mod_right,
        Nat.mod_eq_of_lt (by omega)]

theorem counter (op : Branch) (size : Size) (override z : Bool) (n : Nat) :
    let q := (size.select override).modulus
    let c := (after op q n)%q
    let gate := match op with
      | .loopne => !z | .loope => z | _ => true
    (after op q n)/q = n/q ∧ take op q n z =
      (if op = .jcxz then c == 0 else c != 0 && gate) := by
  let q := (size.select override).modulus
  have hq : 1 < q := by cases size <;> cases override <;> decide
  have h : (n - n%q + (n%q + q - 1)%q)/q = n/q ∧
      ((n - n%q + (n%q + q - 1)%q)%q != 0) = (n%q != 1) := by
    rw [step q n hq]
    cases size <;> cases override <;> simp [q,Size.select,Size.modulus,Size.bits,
      Size.bytes,Size.toggle] <;> split <;>
      (constructor; · omega
       apply Bool.eq_iff_iff.mpr; simp; omega)
  unfold q at h
  cases op <;> simp only [take,after, reduceCtorEq, if_false, if_true, h.1, h.2,
    Bool.and_true, true_and]

end I386Guards
