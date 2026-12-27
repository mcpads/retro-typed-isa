import Proofs.Projection

/-! Find the first index that has no single covering permission. Merge
coverage only after projecting each permission to *whole* elements. -/

namespace Layout

private def gap (last next : Nat) : List Span → Option Nat
  | [] => some next
  | r :: rs =>
    if next < r.lo then some next
    else if r.hi = last then none
    else gap last (max next (r.hi + 1)) rs

private theorem gap_spec {last next : Nat} (runs : List Span)
    (start : next ≤ last) (bound : ∀ r ∈ runs, r.hi ≤ last)
    (sorted : runs.Pairwise fun a b => a.lo ≤ b.lo) :
    First (fun i => next ≤ i ∧ i ≤ last ∧ ¬∃ r ∈ runs, r.has i)
      (gap last next runs) := by
  induction runs generalizing next with
  | nil =>
    exact ⟨⟨Nat.le_refl _, start, by simp⟩, fun _ h => h.1⟩
  | cons r rs ih =>
    have top := bound r (by simp)
    obtain ⟨head, tail⟩ := List.pairwise_cons.mp sorted
    rw [gap]
    split
    next stop =>
      refine ⟨⟨Nat.le_refl _, start, ?_⟩, fun _ h => h.1⟩
      rintro ⟨s, mem, ge, _⟩
      have le : r.lo ≤ s.lo := by
        rcases List.mem_cons.mp mem with eq | inRest
        · simp [eq]
        · exact head s inRest
      omega
    next cont =>
      split
      next done =>
        rintro i ⟨_, _, uncovered⟩
        exact uncovered ⟨r, List.mem_cons_self, by unfold Span.has; omega⟩
      next more =>
        have rest := ih (next := max next (r.hi + 1)) (by omega)
          (fun s h => bound s (List.mem_cons_of_mem _ h)) tail
        apply rest.congr
        intro i
        constructor
        · rintro ⟨_, _, free⟩
          refine ⟨by omega, by omega, ?_⟩
          rintro ⟨s, mem, inside⟩
          rcases List.mem_cons.mp mem with rfl | tailMem
          · unfold Span.has at inside
            omega
          · exact free ⟨s, tailMem, inside⟩
        · rintro ⟨_, _, free⟩
          have miss : ¬r.has i := fun h => free ⟨r, List.mem_cons_self, h⟩
          unfold Span.has at miss
          refine ⟨by omega, by omega, ?_⟩
          rintro ⟨s, mem, inside⟩
          exact free ⟨s, List.mem_cons_of_mem _ mem, inside⟩

variable (t : Layout)

private def byStart (a b : Span) : Bool := a.lo ≤ b.lo

private def runs (allowed : List Span) :=
  (allowed.filterMap t.allowedRun).mergeSort byStart

def firstOutside (allowed : List Span) := gap t.last t.first (t.runs allowed)

def permitted (allowed : List Span) (i : Nat) : Prop :=
  ∃ a ∈ allowed, ∀ b, (t.bytes i).has b → a.has b

private theorem has_run (allowed : List Span) (i : Nat) :
    (∃ r ∈ t.runs allowed, r.has i) ↔ t.selected i ∧ t.permitted allowed i := by
  simp only [runs, List.mem_mergeSort, List.mem_filterMap]
  constructor
  · rintro ⟨r, ⟨a, mem, eq⟩, within⟩
    obtain ⟨sel, full⟩ := (t.allowed_iff a i).mp ⟨r, eq, within⟩
    exact ⟨sel, a, mem, full⟩
  · rintro ⟨sel, a, mem, full⟩
    obtain ⟨r, eq, within⟩ := (t.allowed_iff a i).mpr ⟨sel, full⟩
    exact ⟨r, ⟨a, mem, eq⟩, within⟩

theorem first_outside (allowed : List Span) :
    First (fun i => t.selected i ∧ ¬t.permitted allowed i) (t.firstOutside allowed) := by
  have sorted : (t.runs allowed).Pairwise fun a b => a.lo ≤ b.lo := by
    have h := List.pairwise_mergeSort (le := byStart)
      (by simp [byStart]; intros; omega) (by simp [byStart]; intros; omega)
      (allowed.filterMap t.allowedRun)
    simpa [runs, byStart] using h
  have bound : ∀ r ∈ t.runs allowed, r.hi ≤ t.last := by
    intro r mem
    exact ((t.has_run allowed r.hi).mp ⟨r, mem, r.valid, Nat.le_refl _⟩).1.2
  apply (gap_spec _ t.ordered bound sorted).congr
  intro i
  rw [t.has_run]
  unfold selected
  grind only

end Layout
