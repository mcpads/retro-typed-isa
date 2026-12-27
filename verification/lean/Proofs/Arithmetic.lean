import Proofs.FloorSum

/-! Bounds for the widened u128 arithmetic in the Rust floor_sum loop.
The initial count can be 2^32 and the shifted offset can approach 2^33.
All naturals below are mathematical integers before any machine reduction. -/

namespace Floor

structure Inputs (n p a b : Nat) : Prop where
  count : 0 < n
  period : 0 < p
  countMax : n ≤ 2^32
  periodMax : p ≤ 2^32
  stepMax : a ≤ 2^32
  offsetMax : b ≤ 2 * 2^32

-- Check both products before division or reduction. A bound on a sum
-- of naturals also bounds each term and partial sum.
def safeLoop (n p a b total : Nat) : Prop :=
  if p = 0 ∨ n = 0 then False else
    let step := a % p
    let top := (n - 1) * step + b % p
    let height := top / p
    let next := total + whole n p a b + height
    n * (n - 1) < 2^128 ∧ top < 2^128 ∧ next < 2^128 ∧
      (height ≠ 0 → safeLoop height step p (top % p) next)
termination_by p
decreasing_by exact Nat.mod_lt _ (by omega)

private theorem all_bounded (n : Nat) (f : Nat → Nat) (k : Nat)
    (h : ∀ i, i < n → f i ≤ k) : sum n f ≤ n * k := by
  induction n with
  | zero => simp
  | succ n ih =>
    rw [sum_succ, Nat.succ_mul]
    exact Nat.add_le_add (ih (fun i hi => h i (by omega))) (h _ (by omega))

theorem sum_fits {n p a b : Nat} (size : Inputs n p a b) :
    floorSum n p a b < 2^128 := by
  rw [correct _ _ _ _ size.period]
  have le (i : Nat) (hi : i < n) :
      (i * a + b) / p ≤ 2^32 * 2^32 + 2 * 2^32 := by
    exact Nat.le_trans (Nat.div_le_self _ _) (Nat.add_le_add
      (Nat.mul_le_mul (Nat.le_trans (Nat.le_of_lt hi) size.countMax) size.stepMax) size.offsetMax)
  exact Nat.lt_of_le_of_lt (all_bounded n _ _ le)
    (Nat.lt_of_le_of_lt (Nat.mul_le_mul_right _ size.countMax) (by decide))

private theorem step_safe (n p a b total : Nat) (size : Inputs n p a b)
    (budget : total + floorSum n p a b < 2^128) :
    safeLoop n p a b total := by
  have hn := size.count
  have hp := size.period
  let step := a % p
  let top := (n - 1) * step + b % p
  let height := top / p
  have small := Nat.mod_lt b hp
  have product : n * (n - 1) < 2^128 :=
    Nat.lt_of_le_of_lt (Nat.mul_le_mul size.countMax
      (Nat.le_trans (Nat.sub_le n 1) size.countMax)) (by decide)
  have topLt : top < n * p := by
    have le := Nat.mul_le_mul_left (n - 1) (Nat.le_of_lt (Nat.mod_lt a hp))
    have eq : n * p = (n - 1) * p + p := by
      rw [← Nat.succ_mul, show (n - 1).succ = n by omega]
    exact eq.symm ▸ Nat.add_lt_add_of_le_of_lt le small
  have bound := Nat.mul_le_mul size.countMax size.periodMax
  have heightLt : height < n := (Nat.div_lt_iff_lt_mul hp).mpr topLt
  have topSafe : top < 2^128 := Nat.lt_of_lt_of_le topLt
    (Nat.le_trans bound (by decide))
  rw [safeLoop, if_neg (by omega)]
  rw [floorSum, if_neg (by omega)] at budget
  refine ⟨product, topSafe, ?_, ?_⟩
  · change total + whole n p a b + height < 2^128
    change total + (if height = 0 then _ else _) < _ at budget
    split at budget
    next zero => rwa [zero, Nat.add_zero]
    next more =>
      rw [← Nat.add_assoc, ← Nat.add_assoc] at budget
      exact Nat.lt_of_le_of_lt (Nat.le_add_right _ _) budget
  · intro more
    have positive : 0 < step := by
      apply Nat.pos_of_ne_zero
      intro eq
      apply more
      change ((n - 1) * step + b % p) / p = 0
      simp [eq, Nat.div_eq_of_lt small]
    have next : Inputs height step p (top % p) :=
      ⟨Nat.pos_of_ne_zero more, positive,
       Nat.le_trans (Nat.le_of_lt heightLt) size.countMax,
       Nat.le_trans (Nat.le_of_lt (Nat.mod_lt a hp)) size.periodMax, size.periodMax,
       Nat.le_trans (Nat.le_of_lt (Nat.mod_lt top hp)) (Nat.le_trans size.periodMax (by decide))⟩
    apply step_safe _ _ _ _ _ next
    dsimp only at budget
    rw [if_neg more, ← Nat.add_assoc, ← Nat.add_assoc] at budget
    exact budget
termination_by p
decreasing_by exact Nat.mod_lt _ size.period

theorem safe {n p a b : Nat} (size : Inputs n p a b) :
    safeLoop n p a b 0 := step_safe n p a b 0 size (by simpa using sum_fits size)

end Floor
