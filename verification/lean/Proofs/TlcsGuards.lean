import Proofs.Comparison

/-!
Toshiba CPU900H-44 (condition codes), -61/62 (CP), -77 (DJNZ),
-86 (JR and JRL), -138 (SCC) and -155 (ZCF).
https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=5
The flags come from integer subtraction. Condition bit 2 tests P/V
for selectors 4 and 12. There is no separate parity assignment.
-/
namespace TlcsGuards
open Comparison

theorem cmp_order (h a b : Int)
    (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h) :
    ([6,14,7,15,3,11,1,9,2,10] : List Nat).map
      (fun cc => FlagTests.toshiba cc (status h a b)) = order h a b := by
  have r := agrees h a b false ha hb
  exact (List.cons.inj (List.cons.inj (List.cons.inj (List.cons.inj r).2).2).2).1

-- CPU900H-153. Count set bits across the entire XOR result. A
-- 32-bit operation leaves P/V undefined regardless of that count.
def logical (width n : Nat) : List Nat :=
  let state := packed false (n.testBit (width-1)) (n == 0) false
  let even := (List.range width).countP (fun i => n.testBit i) % 2 == 0
  if width = 32 then [state false, state true] else [state even]

theorem long_parity (n : Nat) :
    (logical 32 n).map (FlagTests.toshiba 4) = [false,true] := by
  simp only [logical, if_true]
  cases n.testBit 31 <;> cases (n == 0) <;> rfl

theorem word_parity :
    logical 16 0x0100 = [0] ∧ logical 16 0x0101 = [1] := by decide

-- SCC replaces exactly one low byte or word of a known long.
def writeLow (n modulus : Nat) (predicate : Bool) :=
  n / modulus * modulus + predicate.toNat

theorem upper (n m : Nat) (p : Bool) (hm : 1 < m) :
    writeLow n m p / m = n / m ∧ writeLow n m p % m = p.toNat := by
  have hp : p.toNat < m := by cases p <;> simp <;> omega
  simp [writeLow, Nat.add_comm, Nat.add_mul_div_right _ _ (show 0 < m by omega),
    Nat.div_eq_of_lt hp, Nat.mod_eq_of_lt hp]

def decrement (m n : Nat) := if n = 0 then m - 1 else n - 1

theorem counter (m n : Nat) (hm : 1 < m) (hn : n < m) :
    decrement m n < m ∧ (decrement m n ≠ 0 ↔ n ≠ 1) ∧
    (decrement m n + 1) % m = n := by
  unfold decrement
  split
  · subst n
    rw [Nat.sub_add_cancel (by omega), Nat.mod_self]
    omega
  · rw [Nat.sub_add_cancel (by omega), Nat.mod_eq_of_lt hn]
    omega

-- CALL pushes the return address, RET consumes it. For XSP=2 on
-- CALL or XSP=0xfffffe on RET the same four bus bytes are involved.
def zcf (zero : Bool) := !zero

def stack (zero : Bool) (grant : Nat → Bool) :=
  !(zcf zero) || (List.range 4).all (fun i => grant ((0xfffffe + i) % 2^24))

theorem both_ends : ∀ z : Bool,
    stack z (· < 2) = z ∧ stack z (· ≥ 0xfffffe) = z ∧
    stack z (fun _ => true) = true := by decide

-- CPU900H-17/18, -43/44, -57 and -85. The condition controls the
-- transfer. Compare two interpretations of the address operand alone:
-- update on address calculation, or update only on a taken transfer.
-- Neither interpretation is assumed to describe the physical chip.
theorem always_taken : ∀ cc : Fin 16,
    (∀ f : Fin 16, FlagTests.toshiba cc.val f.val = true) ↔ cc.val = 8 := by
  decide

-- Even after projection onto A0..A23 a nonzero step of at most four
-- bytes is visible on a subsequent store. This also covers wrapping.
theorem branch_update_agreement (cc : Fin 16) (p delta : Int)
    (step : -4 ≤ delta ∧ delta ≤ 4) :
    (∀ f : Fin 16, (p + delta) % 16777216 =
      (if FlagTests.toshiba cc.val f.val then p + delta else p) % 16777216)
      ↔ delta = 0 ∨ cc.val = 8 := by
  rw [← always_taken cc]
  constructor
  · intro h
    by_cases d : delta = 0
    · exact Or.inl d
    right
    intro f
    specialize h f
    split at h
    · assumption
    · omega
  · rintro (rfl | taken) f
    · simp
    · rw [if_pos (taken f)]

end TlcsGuards
