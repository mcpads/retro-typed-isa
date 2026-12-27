/-! Ownership gaps in a half-open interval. The scan receives ranges
ordered by start whose starts are below the limit. A write may straddle
either boundary, and the lower bound may exceed the upper bound. -/
namespace Image

abbrev Spans := List (Nat × Nat)

def contains (xs : Spans) (i : Nat) := ∃ p ∈ xs, p.1 ≤ i ∧ i < p.2

def emit (a b : Nat) (rest : Spans) : Spans :=
  if a < b then (a,b) :: rest else rest

def gaps (lo hi : Nat) : Spans → Spans
  | [] => emit lo hi []
  | (a,b) :: xs => emit lo a (gaps (max lo b) hi xs)

theorem emit_iff (a b i : Nat) (xs : Spans) :
    contains (emit a b xs) i ↔ (a ≤ i ∧ i < b) ∨ contains xs i := by
  by_cases h : a < b
  · simp [contains, emit, h]
  · have : ¬(a ≤ i ∧ i < b) := by omega
    simp [emit, h, this]

theorem gap_iff (xs : Spans) (lo hi i : Nat)
    (sorted : xs.Pairwise (fun x y => x.1 ≤ y.1))
    (starts : ∀ p ∈ xs, p.1 < hi) :
    contains (gaps lo hi xs) i ↔ lo ≤ i ∧ i < hi ∧ ¬contains xs i := by
  induction xs generalizing lo with
  | nil => rw [gaps, emit_iff]; simp [contains]
  | cons p xs ih =>
    obtain ⟨a,b⟩ := p
    obtain ⟨head, rest⟩ := List.pairwise_cons.mp sorted
    obtain ⟨lt, tail⟩ := List.forall_mem_cons.mp starts
    have ordered : contains xs i → a ≤ i := by
      rintro ⟨q, h, le, _⟩
      exact Nat.le_trans (head q h) le
    have split : contains ((a,b) :: xs) i ↔ (a ≤ i ∧ i < b) ∨ contains xs i := by
      simp [contains]
    rw [gaps, emit_iff, ih _ rest tail, split]
    change a < hi at lt
    by_cases h : contains xs i
    · have := ordered h
      simp [h]; omega
    · simp [h]; omega

end Image
