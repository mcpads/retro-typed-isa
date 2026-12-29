import Proofs.ArmGuard

/-! ARM DDI 0100I A4.1.2, A4.1.61, A4.1.65 and A5.1. Compute
architectural flags in unbounded arithmetic. Shift a single bit at a
time, including one carry input for a rotate through extend. -/
namespace Arm.Carry
open Arm.Predicate Arm.Guard Comparison

-- Sign and zero describe the result after narrowing. V describes the
-- exact signed result. Subtraction consumes one extra unit for clear C.
private def result (h d : Int) (c : Bool) : Flags :=
  nzcv (decide (wrap h d < 0)) (decide (wrap h d = 0)) c (overflow h d)

def adc (h a b : Int) (c : Bool) : Flags :=
  result h (signed h a + signed h b + c.toNat) (decide (2*h ≤ a+b+c.toNat))

def sbc (h a b : Int) (c : Bool) : Flags :=
  result h (signed h a - signed h b - (!c).toNat) (decide (b + (!c).toNat ≤ a))

-- The unsigned and signed readings agree on the low word, including
-- two maximal inputs plus carry and the most negative input pair.
theorem addition (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h) (hb : 0 ≤ b ∧ b < 2*h)
    (c : Bool) :
    let u := a+b+c.toNat
    let low := if u < 2*h then u else u - 2*h
    wrap h (signed h a + signed h b + c.toNat) = signed h low := by
  cases c <;> simp only [Bool.toNat] <;>
    unfold wrap signed <;> grind

theorem complement (h a b : Int) (c : Bool) :
    sbc h a b c = adc h a (2*h-1-b) c := by
  have comp : signed h (2*h-1-b) = -signed h b - 1 := by unfold signed; grind
  unfold sbc adc
  rw [comp]
  cases c <;> simp only [Bool.not_true, Bool.not_false, Bool.toNat] <;> congr 1 <;> grind

inductive Shift where
  | lsl | lsr | asr | ror | rrx

abbrev Word := Nat × Bool

def push (x : Nat) (bit : Bool) : Word :=
  (x / 2 + 2147483648 * bit.toNat, x % 2 == 1)

def tick (kind : Shift) (s : Word) : Word :=
  let sign := decide (s.1 ≥ 2147483648)
  match kind with
  | .lsl => ((s.1 * 2) % 4294967296, sign)
  | .lsr => push s.1 false
  | .asr => push s.1 sign
  | .ror => push s.1 (s.1 % 2 == 1)
  | .rrx => push s.1 s.2

def shift (kind : Shift) : Nat → Word → Word
  | 0, s => s
  | n + 1, s => shift kind n (tick kind s)

-- Two inputs with the same sign overflow precisely when the sign
-- changes. This characterization includes a carry into the low bit.
theorem overflow_iff (h a b : Int) (ha : 0 ≤ a ∧ a < 2*h)
    (hb : 0 ≤ b ∧ b < 2*h) (c : Bool) :
    let d := signed h a + signed h b + c.toNat
    overflow h d = decide ((a < h ∧ b < h ∧ wrap h d < 0) ∨
      (h ≤ a ∧ h ≤ b ∧ 0 ≤ wrap h d)) := by
  cases c <;> simp only [overflow, Bool.toNat] <;> unfold signed wrap <;> grind

-- The old bit zero exits into carry. The old C is bit 32 of the
-- 33-bit dividend, independently of the carry used for arithmetic.
theorem extended (x : Nat) (c : Bool) :
    let r := tick .rrx (x,c)
    2*r.1 + r.2.toNat = 4294967296*c.toNat + x := by
  have eq : (x % 2 == 1).toNat = x % 2 := by
    by_cases h : x % 2 = 1
    · simp [h]
    · simp [show x % 2 = 0 by omega]
  simp only [tick, push, eq]
  omega

theorem arithmetic_right (x : Nat) (hx : x < 4294967296) :
    signed 2147483648 (tick .asr (x, false)).1 = signed 2147483648 x / 2 := by
  by_cases h : x ≥ 2147483648 <;> simp [tick, push, signed, h] <;> split <;> omega

theorem range (kind : Shift) (n : Nat) (s : Word) (h : s.1 < 4294967296) :
    (shift kind n s).1 < 4294967296 := by
  induction n generalizing s with
  | zero => exact h
  | succ n ih =>
    apply ih
    have bound (b : Bool) : b.toNat ≤ 1 := by cases b <;> decide
    cases kind <;> simp only [tick, push]
    · exact Nat.mod_lt _ (by decide)
    all_goals
      apply Nat.lt_of_le_of_lt (Nat.add_le_add_left (Nat.mul_le_mul_left _ (bound _)) _)
      omega

-- Splitting an incoming set on C must not let a rotate see one C
-- while the enclosing instruction consumes the other.
theorem partition (cc : Condition) (op : Bool → Effect) (old : List Flags) (f : Flags) :
    f ∈ send cc (fun a => op (a.val.testBit 1) a) old ↔
      f ∈ send cc (op false) (old.filter (fun a => !(a.val.testBit 1))) ∨
      f ∈ send cc (op true) (old.filter (fun a => a.val.testBit 1)) := by
  simp only [send, List.mem_flatMap, List.mem_filter, Bool.not_eq_true']
  constructor
  · rintro ⟨a, prior, after⟩
    cases eq : a.val.testBit 1 with
    | false => left; exact ⟨a, ⟨prior, by simp [eq]⟩, by simpa [step, eq] using after⟩
    | true => right; exact ⟨a, ⟨prior, eq⟩, by simpa [step, eq] using after⟩
  · rintro (⟨a, ⟨prior, eq⟩, after⟩ | ⟨a, ⟨prior, eq⟩, after⟩)
    · exact ⟨a, prior, by simpa [step, eq] using after⟩
    · exact ⟨a, prior, by simpa [step, eq] using after⟩

-- An ADC of zero and zero, conditional on incoming C, always
-- leaves C clear. No instruction outcome allows a subsequent STRCS.
theorem zeroes : answer 2 (send 2 (fun f =>
    [adc (2^31) 0 0 (f.val.testBit 1)]) entry) = some false := by decide

end Arm.Carry
