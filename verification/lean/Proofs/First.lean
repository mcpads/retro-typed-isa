import Std

/-! A result names the least witness or certifies that none exists.
Used for indices and addresses, independently of any search algorithm. -/

def First (p : Nat → Prop) : Option Nat → Prop
  | none => ∀ i, ¬p i
  | some i => p i ∧ ∀ j, p j → i ≤ j

namespace First

variable {p q : Nat → Prop} {a b : Option Nat}

theorem congr (ha : First p a) (h : ∀ i, p i ↔ q i) : First q a := by
  rwa [show q = p from funext fun i => propext (h i).symm]

theorem unique (ha : First p a) (hb : First p b) : a = b := by
  cases a <;> cases b
  · rfl
  · exact (ha _ hb.1).elim
  · exact (hb _ ha.1).elim
  · exact congrArg some (Nat.le_antisymm (ha.2 _ hb.1) (hb.2 _ ha.1))

def earlier : Option Nat → Option Nat → Option Nat
  | none, x | x, none => x
  | some i, some j => some (min i j)

theorem union (ha : First p a) (hb : First q b) :
    First (fun i => p i ∨ q i) (earlier a b) := by
  cases a with
  | none =>
    change ∀ i, ¬p i at ha
    exact hb.congr fun i => by simp [ha i]
  | some i =>
    cases b with
    | none =>
      change ∀ i, ¬q i at hb
      exact ha.congr fun i => by simp [hb i]
    | some j =>
      constructor
      · by_cases le : i ≤ j
        · rw [Nat.min_eq_left le]
          exact Or.inl ha.1
        · rw [Nat.min_eq_right (by omega : j ≤ i)]
          exact Or.inr hb.1
      · rintro k (h | h)
        · exact Nat.le_trans (Nat.min_le_left ..) (ha.2 k h)
        · exact Nat.le_trans (Nat.min_le_right ..) (hb.2 k h)

theorem scan (test : Nat → Bool) (xs : List Nat) (order : xs.Pairwise (· < ·)) :
    First (fun i => i ∈ xs ∧ test i) (xs.find? test) := by
  induction xs with
  | nil => simp [First]
  | cons x xs ih =>
    obtain ⟨before, rest⟩ := List.pairwise_cons.mp order
    by_cases yes : test x = true
    · simp only [List.find?_cons, yes, First, List.mem_cons]
      refine ⟨by simp, ?_⟩
      rintro i ⟨rfl | mem, _⟩
      · exact Nat.le_refl _
      · exact Nat.le_of_lt (before i mem)
    · simp only [List.find?_cons, Bool.eq_false_iff.mpr yes]
      apply (ih rest).congr
      intro i
      by_cases eq : i = x
      · simp [eq, yes]
      · simp [eq]

theorem range (lo hi : Nat) (test : Nat → Bool) (h : lo ≤ hi) :
    First (fun i => lo ≤ i ∧ i ≤ hi ∧ test i)
      ((List.range' lo (hi - lo + 1)).find? test) := by
  apply (scan test _ (List.pairwise_lt_range' 1)).congr
  intro i
  simp only [List.mem_range', Nat.one_mul]
  constructor
  · rintro ⟨⟨j, hj, rfl⟩, hit⟩
    exact ⟨by omega, by omega, hit⟩
  · rintro ⟨_, _, hit⟩
    exact ⟨⟨i - lo, by omega, by omega⟩, hit⟩

end First
