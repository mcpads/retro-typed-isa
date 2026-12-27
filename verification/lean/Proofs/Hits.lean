import Proofs.FloorSum

/-! Counting misses rather than enumerating the selected bytes. This path
is needed only after the first residue misses, hence width ≤ period. -/

namespace Floor

def hit (p a b width i : Nat) : Prop := (i * a + b) % p < width

def hits (n p a b width : Nat) : Bool :=
  floorSum n p a (b + p - width) - floorSum n p a b < n

private theorem carry (v p width : Nat) (hw : 0 < width) (le : width ≤ p) :
    (v + (p - width)) / p = v / p + if v % p < width then 0 else 1 := by
  have hp : 0 < p := by omega
  have lt : p - width < p := by omega
  rw [Nat.add_div hp, Nat.div_eq_of_lt lt, Nat.mod_eq_of_lt lt]
  split <;> split <;> omega

theorem missed (p a b width : Nat) (hw : 0 < width) (le : width ≤ p)
    (n : Nat) :
    floorSum n p a (b + p - width) =
      floorSum n p a b + sum n (fun i => if (i * a + b) % p < width then 0 else 1) := by
  have hp : 0 < p := by omega
  rw [correct _ _ _ _ hp, correct _ _ _ _ hp, ← sum_add]
  apply sum_congr
  intro i _
  rw [show b + p - width = b + (p - width) by omega, ← Nat.add_assoc, carry _ _ _ hw le]

private theorem misses (n : Nat) (test : Nat → Bool) :
    let m := sum n (fun i => if test i then 0 else 1)
    m ≤ n ∧ (m < n ↔ ∃ i < n, test i) := by
  induction n with
  | zero => simp
  | succ n ih =>
    dsimp only at *
    rw [sum_succ]
    have extend : (∃ i < n + 1, test i) ↔ (∃ i < n, test i) ∨ test n := by
      constructor
      · rintro ⟨i, lt, h⟩
        by_cases eq : i = n
        · exact Or.inr (eq ▸ h)
        · exact Or.inl ⟨i, by omega, h⟩
      · rintro (⟨i, lt, h⟩ | h)
        · exact ⟨i, by omega, h⟩
        · exact ⟨n, by omega, h⟩
    rw [extend, ← ih.2]
    split
    · exact ⟨by omega, iff_of_true (by omega) (Or.inr (by assumption))⟩
    next no => simp [no, ih.1]

theorem hits_iff (n p a b width : Nat) (hw : 0 < width) (le : width ≤ p) :
    hits n p a b width ↔ ∃ i < n, hit p a b width i := by
  rw [hits, missed _ _ _ _ hw le, Nat.add_sub_cancel_left, decide_eq_true_eq]
  simpa [hit] using (misses n (fun i => decide ((i * a + b) % p < width))).2

end Floor
