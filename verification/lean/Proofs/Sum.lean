import Std

/-! Finite sums used to justify the row/column exchange in floor_sum. -/

namespace Floor

def sum (n : Nat) (f : Nat → Nat) := ((List.range n).map f).sum

theorem sum_congr {n : Nat} {f g : Nat → Nat} (h : ∀ i, i < n → f i = g i) :
    sum n f = sum n g := by
  unfold sum
  exact congrArg List.sum (List.map_congr_left fun i hi => h i (List.mem_range.mp hi))

@[simp] theorem sum_zero (f : Nat → Nat) : sum 0 f = 0 := rfl

theorem sum_succ (n : Nat) (f : Nat → Nat) : sum (n + 1) f = sum n f + f n := by
  simp [sum, List.range_succ]

theorem sum_const (n c : Nat) : sum n (fun _ => c) = n * c := by
  induction n with
  | zero => simp
  | succ n ih => rw [sum_succ, ih, Nat.succ_mul]

theorem sum_add (n : Nat) (f g : Nat → Nat) :
    sum n (fun i => f i + g i) = sum n f + sum n g := by
  induction n with
  | zero => simp
  | succ n ih => rw [sum_succ, ih, sum_succ n f, sum_succ n g]; omega

theorem triangle (n a : Nat) : sum n (fun i => i * a) = n * (n - 1) / 2 * a := by
  have eq : sum n id = n * (n - 1) / 2 := by
    simp [sum, List.range_eq_range', List.sum_range']
  rw [← eq]
  clear eq
  induction n with
  | zero => simp
  | succ n ih => rw [sum_succ, sum_succ n id, ih, Nat.add_mul]; rfl

theorem transpose (n m : Nat) (f : Nat → Nat → Nat) :
    sum n (fun i => sum m (f i)) = sum m (fun j => sum n (fun i => f i j)) := by
  induction n with
  | zero => simp [sum_const]
  | succ n ih =>
    rw [sum_succ, ih]
    simp only [sum_succ, sum_add]

theorem reverse (n : Nat) (f : Nat → Nat) :
    sum n f = sum n (fun i => f (n - 1 - i)) := by
  have h : (List.range n).reverse = (List.range n).map (n - 1 - ·) := by
    simpa only [Nat.zero_add, ← List.range_eq_range'] using
      (List.reverse_range' (s := 0) (n := n))
  unfold sum
  rw [← List.sum_reverse, ← List.map_reverse, h, List.map_map]
  rfl

theorem count (n k : Nat) (le : k ≤ n) :
    sum n (fun i => if i < k then 1 else 0) = k := by
  induction n with
  | zero => simp [Nat.eq_zero_of_le_zero le]
  | succ n ih =>
    rw [sum_succ]
    by_cases lt : n < k
    · rw [if_pos lt, sum_congr (g := fun _ => 1) (fun i hi => if_pos (Nat.lt_trans hi lt)), sum_const]
      omega
    · rw [if_neg lt, ih (by omega), Nat.add_zero]

end Floor
