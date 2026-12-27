import Proofs.Rows

/-! The Euclidean reduction used by `StridedSpan::first_shared_byte`.
Model arithmetic with naturals. A nonempty prefix and a positive period
are invariants of every recursive call in the nontrivial case. -/

namespace Floor

def whole (n p a b : Nat) :=
  n * (n - 1) / 2 * (a / p) + n * (b / p)

private theorem extract (n p a b : Nat) (hp : 0 < p) :
    columns n p a b = whole n p a b + columns n p (a % p) (b % p) := by
  have term (i : Nat) : (i * a + b) / p =
      (i * (a / p) + b / p) + (i * (a % p) + b % p) / p := by
    have eq : i * a + b = (i * (a % p) + b % p) + (i * (a / p) + b / p) * p := by
      calc
        _ = i * (a % p + a / p * p) + (b % p + b / p * p) := by
          rw [Nat.mod_add_div', Nat.mod_add_div']
        _ = _ := by rw [Nat.mul_add, Nat.add_mul, Nat.mul_assoc]; omega
    rw [eq, Nat.add_mul_div_right _ _ hp, Nat.add_comm]
  unfold columns
  rw [show (fun i => (i * a + b) / p) = _ from funext term, sum_add, sum_add, triangle, sum_const]; rfl

-- Remove complete periods, count the residual rows, then exchange axes.
def floorSum (n p a b : Nat) : Nat :=
  if n = 0 ∨ p = 0 then 0
  else
    let step := a % p
    let top := (n - 1) * step + b % p
    let height := top / p
    if height = 0 then whole n p a b
    else whole n p a b + height + floorSum height step p (top % p)
termination_by p
decreasing_by exact Nat.mod_lt _ (by omega)

theorem correct (n p a b : Nat) (hp : 0 < p) :
    floorSum n p a b = sum n (fun i => (i * a + b) / p) := by
  change floorSum n p a b = columns n p a b
  rw [floorSum]
  split
  next zero =>
    rw [show n = 0 by omega]
    rfl
  next nonzero =>
    rw [extract n p a b hp]
    dsimp only
    split
    next empty => rw [no_rows empty, Nat.add_zero]
    next more =>
      have small := Nat.mod_lt b hp
      have positive : 0 < a % p := by
        apply Nat.pos_of_ne_zero
        intro h
        simp [h, Nat.div_eq_of_lt small] at more
      rw [rows (by omega : 0 < n) hp positive small, Nat.add_assoc]
      exact congrArg (whole n p a b + ·) (congrArg (_ + ·) (correct _ _ _ _ positive))
termination_by p
decreasing_by exact Nat.mod_lt _ hp

end Floor
