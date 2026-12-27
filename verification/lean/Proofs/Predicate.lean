/-! A condition is an observation of up to five independent bits. Its
required inputs are exactly those for which two states differing only
in that bit can produce different decisions. -/
namespace Predicate

abbrev Test := Nat → Bool

private def pack : Nat → Test → Nat
  | 0, _ => 0
  | n+1, p => (if p 0 then 1 else 0) + 2 * pack n (fun i => p (i+1))

private theorem bit_pack (p : Test) (n i : Nat) (h : i < n) :
    (pack n p).testBit i = p i := by
  induction n generalizing i p with
  | zero => omega
  | succ n ih =>
    rw [pack]
    cases i with
    | zero => rw [Nat.testBit_zero]; split <;> simp_all <;> omega
    | succ i =>
      rw [Nat.testBit_succ]
      have half (x : Nat) : ((if p 0 then 1 else 0) + 2*x) / 2 = x := by split <;> omega
      rw [half]
      exact ih _ _ (by omega)

def table (p : Test) := pack 32 p

def inputs (p : Test) :=
  pack 5 fun bit => (List.range 32).any fun x => p x != p (x ^^^ 2^bit)

theorem table_bit (p : Test) (x : Nat) (h : x < 32) : (table p).testBit x = p x :=
  bit_pack p 32 x h

theorem input_iff (p : Test) (bit : Nat) (h : bit < 5) :
    (inputs p).testBit bit ↔ ∃ x < 32, p x ≠ p (x ^^^ 2^bit) := by
  unfold inputs
  rw [bit_pack _ _ _ h]
  simp [List.any_eq_true]

private theorem high (x i : Nat) (small : x < 32) (large : 5 ≤ i) :
    x.testBit i = false := by
  have hx : x < 2^i := Nat.lt_of_lt_of_le small (Nat.pow_le_pow_right (n := 2) (by decide) large)
  simp [Nat.testBit_eq_decide_div_mod_eq, Nat.div_eq_of_lt hx]

-- Remove disagreements from the highest bit down. Every step either
-- preserves the word or flips one bit proved irrelevant.
private theorem replace (p : Test) (k : Nat) (hk : k ≤ 5)
    (x y : Nat) (hx : x < 32)
    (agree : ∀ i < 5, (inputs p).testBit i → x.testBit i = y.testBit i)
    (suffix : ∀ i ≥ k, x.testBit i = y.testBit i) : p x = p y := by
  induction k generalizing x with
  | zero => rw [Nat.eq_of_testBit_eq fun i => suffix i (by omega)]
  | succ k ih =>
    by_cases equal : x.testBit k = y.testBit k
    · apply ih (by omega) x hx agree
      intro i hi
      rcases Nat.eq_or_lt_of_le hi with rfl | lt
      · exact equal
      · exact suffix i lt
    have unused (h : (inputs p).testBit k) : False := equal (agree k hk h)
    have unchanged : p x = p (x ^^^ 2^k) := by
      apply Classical.byContradiction
      intro change
      exact unused ((input_iff p k hk).mpr ⟨x, hx, change⟩)
    rw [unchanged]
    apply ih (by omega) _ (Nat.xor_lt_two_pow (n := 5) hx (Nat.pow_lt_pow_right (a := 2) (by decide) hk))
    · intro i hi used
      have ne : k ≠ i := by rintro rfl; exact unused used
      simp [Nat.testBit_xor, ne, agree i hi used]
    · intro i hi
      rcases Nat.eq_or_lt_of_le hi with rfl | lt
      · simp [Nat.testBit_xor]; grind
      · simp [Nat.testBit_xor, Nat.ne_of_lt lt, suffix i lt]

theorem sufficient (p : Test) (x y : Nat) (hx : x < 32) (hy : y < 32)
    (agree : ∀ i < 5, (inputs p).testBit i → x.testBit i = y.testBit i) :
    p x = p y :=
  replace p 5 (by decide) x y hx agree
    (fun i hi => by rw [high x i hx hi, high y i hy hi])

end Predicate
