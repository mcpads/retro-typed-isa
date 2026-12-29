import Proofs.Choices

/-! Queue progress for bounded guarded alternatives, independent of
the instructions. Flatten the finite inventory of points, statuses
and tracked values into cells. A presence cell can represent discovery
even if no registers are tracked. -/
namespace GuardedBudget
open Choices (Values join)

private theorem ordered_subset {xs ys : List Nat}
    (prior : xs.Pairwise (· < ·)) (later : ys.Pairwise (· < ·))
    (incl : xs ⊆ ys) : xs.Sublist ys := by
  induction ys generalizing xs with
  | nil =>
    rw [List.subset_nil.mp incl]
    exact List.nil_sublist _
  | cons y ys ih =>
    cases xs with
    | nil => exact List.nil_sublist _
    | cons x xs =>
      obtain ⟨first, rest⟩ := List.pairwise_cons.mp later
      have ⟨least, tail⟩ := List.pairwise_cons.mp prior
      by_cases h : x = y
      · subst y
        apply List.Sublist.cons_cons _ (ih tail rest _)
        intro z hz
        exact (List.mem_cons.mp (incl (by simp [hz]))).resolve_left (Nat.ne_of_gt (least z hz))
      · have yx := first x ((List.mem_cons.mp (incl (by simp))).resolve_left h)
        apply List.Sublist.cons _ (ih prior rest _)
        intro z hz
        apply (List.mem_cons.mp (incl hz)).resolve_left
        rcases List.mem_cons.mp hz with rfl | member
        · exact h
        · have := least z member; omega

def valid (limit : Nat) : Values → Prop
  | none => True
  | some xs => xs.Pairwise (· < ·) ∧ xs.length ≤ limit

abbrev Cell (limit : Nat) := {row // valid limit row}
variable {limit : Nat}

def offer (a : Cell limit) (input : Values) : Cell limit :=
  ⟨join limit a.val input, by
    cases a.val <;> cases input <;> simp only [join] <;> try trivial
    split
    next fits => exact ⟨Choices.ordered_union _ _, fits⟩
    · trivial⟩

-- The last unit pays for dropping the entire refinement to unknown.
def remaining (a : Cell limit) : Nat :=
  match a.val with
  | none => 0
  | some xs => limit + 1 - xs.length

theorem decreases (a : Cell limit) (input : Values) (changed : offer a input ≠ a) :
    remaining (offer a input) < remaining a := by
  have ne : (offer a input).val ≠ a.val := fun h => changed (Subtype.ext h)
  have before := a.property
  have after := (offer a input).property
  unfold remaining
  cases old : a.val with
  | none => simp [offer, old, join] at ne
  | some xs =>
    rw [old] at before ne
    have ⟨sorted, fits⟩ := before
    cases new : (offer a input).val with
    | none =>
      change 0 < limit + 1 - xs.length
      omega
    | some ys =>
      rw [new] at after ne
      have ⟨ordered, bound⟩ := after
      change join limit a.val input = some ys at new
      rw [old] at new
      have sub : xs.Sublist ys := ordered_subset sorted ordered fun {x} hx =>
        ((Choices.join_exact new).2.2 x).mpr (.inl hx)
      have diff : xs.length ≠ ys.length := fun eq => ne (congrArg some (sub.eq_of_length eq).symm)
      have := sub.length_le
      change limit + 1 - ys.length < limit + 1 - xs.length
      omega

-- Count pops and strict changes. A multiple-register update may be
-- charged one cell at a time. Coalescing pending visits costs less.
inductive Prefix (limit : Nat) : List (Cell limit) → Nat → Nat → Prop where
  | stop (cells pending) : Prefix limit cells pending 0
  | pop {cells pending n} (tail : Prefix limit cells pending n) :
      Prefix limit cells (pending+1) (n+1)
  | change {left right a input pending next n}
      (changed : offer a input ≠ a) (enqueue : next ≤ pending+1)
      (tail : Prefix limit (left ++ offer a input :: right) next n) :
      Prefix limit (left ++ a :: right) pending (n+1)

theorem bounded {cells pending n} (run : Prefix limit cells pending n) :
    n ≤ 2 * (cells.map remaining).sum + pending := by
  induction run with
  | stop => omega
  | pop _ ih => omega
  | change changed enqueue _ ih =>
    have := decreases _ _ changed
    simp only [List.map_append, List.map_cons, List.sum_append, List.sum_cons] at *
    omega

theorem finite (cells : List (Cell limit)) (pending : Nat) :
    ¬ ∀ n, Prefix limit cells pending n := by
  intro all
  have := bounded (all (2 * (cells.map remaining).sum + pending + 1))
  omega

end GuardedBudget
