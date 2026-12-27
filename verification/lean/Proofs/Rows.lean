import Proofs.Sum

/-! Count pairs (i,j) with i < n and (j+1)*p ≤ i*a+b. Splitting the
sum by row instead of column exchanges step and period. Reverse both
coordinates to count an initial segment in each row. -/

namespace Floor

def columns (n p a b : Nat) := sum n fun i => (i * a + b) / p

private theorem cell {n p a b i j : Nat} (hp : 0 < p) (ha : 0 < a)
    (hi : i < n) (hj : j < ((n - 1) * a + b) / p) :
    ((n - 1) * a + b) / p - 1 - j < ((n - 1 - i) * a + b) / p ↔
      i < (j * p + ((n - 1) * a + b) % p) / a + 1 := by
  let top := (n - 1) * a + b
  have hcol : (n - 1 - i) * a + b + i * a = top := by
    rw [Nat.add_right_comm, ← Nat.add_mul, Nat.sub_add_cancel (by omega)]
  have hrow : (top / p - 1 - j + 1) * p + j * p = top / p * p := by
    rw [← Nat.add_mul, show top / p - 1 - j + 1 + j = top / p by unfold top; omega]
  have eq := Nat.div_add_mod' top p
  rw [Nat.lt_iff_add_one_le, Nat.le_div_iff_mul_le hp, Nat.lt_succ_iff, Nat.le_div_iff_mul_le ha]
  change (top / p - 1 - j + 1) * p ≤ (n - 1 - i) * a + b ↔ i * a ≤ j * p + top % p
  omega

private theorem row_bound {n p a b j : Nat} (hn : 0 < n) (ha : 0 < a) (hb : b < p)
    (hj : j < ((n - 1) * a + b) / p) :
    (j * p + ((n - 1) * a + b) % p) / a + 1 ≤ n := by
  let top := (n - 1) * a + b
  have h := Nat.mul_le_mul_right p (show j + 1 ≤ top / p from hj)
  rw [Nat.succ_mul] at h
  have eq := Nat.div_add_mod' top p
  have decomp : n * a = (n - 1) * a + a := by
    rw [← Nat.succ_mul, show (n - 1).succ = n by omega]
  rw [← Nat.lt_iff_add_one_le, Nat.div_lt_iff_lt_mul ha]
  unfold top at *
  omega

private theorem as_grid {n p : Nat} (a b : Nat) :
    columns n p a b = sum n fun i =>
      sum (((n - 1) * a + b) / p) fun j => if j < (i * a + b) / p then 1 else 0 := by
  apply sum_congr
  intro i hi
  have le := Nat.mul_le_mul_right a (show i ≤ n - 1 by omega)
  exact (count _ _ (Nat.div_le_div_right (Nat.add_le_add_right le b))).symm

theorem rows {n p a b : Nat} (hn : 0 < n) (hp : 0 < p) (ha : 0 < a) (hb : b < p) :
    let top := (n - 1) * a + b
    let height := top / p
    columns n p a b = height + columns height a p (top % p) := by
  dsimp only
  rw [as_grid a b, transpose, reverse]
  let height := ((n - 1) * a + b) / p
  have units : height = sum height (fun _ => 1) := by rw [sum_const, Nat.mul_one]
  unfold columns
  rw [Nat.add_comm height]
  conv => rhs; rhs; rw [units]
  rw [← sum_add]
  apply sum_congr
  intro j hj
  rw [reverse, ← count n _ (row_bound hn ha hb hj)]
  apply sum_congr
  intro i hi
  simp only [cell hp ha hi hj]

theorem no_rows {n p a b : Nat}
    (empty : ((n - 1) * a + b) / p = 0) : columns n p a b = 0 := by
  rw [as_grid a b, empty]
  simp [sum_const]

end Floor
