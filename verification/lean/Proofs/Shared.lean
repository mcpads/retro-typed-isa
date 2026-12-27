import Proofs.Residue
import Proofs.Search

/-! The first byte common to two elements is the later of their starts.
Only starts that lie inside the other progression's extent need checking. -/

private theorem First.project {p q : Nat → Prop} {x : Option Nat} (best : First p x)
    (f : Nat → Nat) (mono : ∀ i j, i ≤ j → f i ≤ f j)
    (image : ∀ b, q b ↔ ∃ i, p i ∧ f i = b) : First q (x.map f) := by
  cases x with
  | none =>
    intro b h
    obtain ⟨i, hi, _⟩ := (image b).mp h
    exact best i hi
  | some i =>
    refine ⟨(image _).mpr ⟨i, best.1, rfl⟩, ?_⟩
    intro b h
    obtain ⟨j, hj, rfl⟩ := (image b).mp h
    exact mono i j (best.2 j hj)

namespace Layout

variable (t u : Layout)

def window := t.startsIn (u.start u.first) (u.bytes u.last).hi

private theorem window_iff (i : Nat) :
    (∃ r, t.window u = some r ∧ r.has i) ↔ t.selected i ∧ u.inside (t.start i) :=
  t.starts_iff _ _ i

def startIn : Option Nat :=
  (t.window u).bind fun r =>
    let offset := t.start r.lo - u.start u.first
    let n := r.hi - r.lo + 1
    (Floor.search n u.stride t.stride offset u.width).map fun i => t.start (r.lo + i)

private theorem index_hit {r : Span} (win : t.window u = some r) (i : Nat)
    (within : i < r.hi - r.lo + 1) :
    t.selected (r.lo + i) ∧
      (u.covers (t.start (r.lo + i)) ↔
        Floor.hit u.stride t.stride (t.start r.lo - u.start u.first) u.width i) := by
  have h := r.valid
  have left := ((t.window_iff u r.lo).mp ⟨r, win, Nat.le_refl _, h⟩).2.1
  obtain ⟨sel, range⟩ := (t.window_iff u (r.lo + i)).mp ⟨r, win, by unfold Span.has; omega⟩
  refine ⟨sel, ?_⟩
  rw [u.residue_iff _ range, t.start_add, Floor.hit,
    show t.start r.lo + i * t.stride - u.start u.first =
      i * t.stride + (t.start r.lo - u.start u.first) by omega]

theorem start_in (t u : Layout) :
    First (fun b => t.startsAt b ∧ u.covers b) (t.startIn u) := by
  rw [startIn]
  cases win : t.window u with
  | none =>
    rintro b ⟨⟨i, sel, rfl⟩, covered⟩
    obtain ⟨r, eq, _⟩ := (t.window_iff u i).mpr ⟨sel, u.within_extent _ covered⟩
    simp [win] at eq
  | some r =>
    apply (Floor.search_spec (r.hi - r.lo + 1) u.stride t.stride
      (t.start r.lo - u.start u.first) u.width (by omega) u.step u.nonempty).project
      (fun i => t.start (r.lo + i)) (fun i j h => t.monotone (Nat.add_le_add_left h _))
    intro b
    constructor
    · rintro ⟨⟨i, sel, rfl⟩, covered⟩
      obtain ⟨s, eq, inside⟩ := (t.window_iff u i).mpr ⟨sel, u.within_extent _ covered⟩
      rw [win] at eq
      cases eq
      have lt : i - r.lo < r.hi - r.lo + 1 := by unfold Span.has at inside; omega
      refine ⟨i - r.lo, ⟨lt, (t.index_hit u win _ lt).2.mp ?_⟩, ?_⟩
      · rwa [Nat.add_sub_of_le inside.1]
      · rw [Nat.add_sub_of_le inside.1]
    · rintro ⟨i, ⟨lt, hit⟩, rfl⟩
      obtain ⟨sel, iff⟩ := t.index_hit u win _ lt
      exact ⟨⟨_, sel, rfl⟩, iff.mpr hit⟩

def firstSharedByte := First.earlier (t.startIn u) (u.startIn t)

private theorem later_start (b : Nat) (ht : t.covers b) (hu : u.covers b) :
    ∃ c, c ≤ b ∧ ((t.startsAt c ∧ u.covers c) ∨ (u.startsAt c ∧ t.covers c)) := by
  obtain ⟨i, sel, x, y⟩ := ht
  obtain ⟨j, ok, r, s⟩ := hu
  by_cases le : t.start i ≤ u.start j
  · exact ⟨_, r, Or.inr ⟨⟨j, ok, rfl⟩, i, sel, le, Nat.le_trans r y⟩⟩
  · exact ⟨_, x, Or.inl ⟨⟨i, sel, rfl⟩, j, ok, Nat.le_of_not_ge le, Nat.le_trans x s⟩⟩

theorem shared_byte :
    First (fun b => t.covers b ∧ u.covers b) (t.firstSharedByte u) := by
  have candidates := (t.start_in u).union (u.start_in t)
  rw [← firstSharedByte] at candidates
  cases h : t.firstSharedByte u <;> rw [h] at candidates
  · rintro b ⟨ht, hu⟩
    obtain ⟨c, _, yes⟩ := t.later_start u b ht hu
    exact candidates c yes
  · constructor
    · rcases candidates.1 with ⟨start, ok⟩ | ⟨start, ok⟩
      · exact ⟨t.start_covered _ start, ok⟩
      · exact ⟨ok, u.start_covered _ start⟩
    · rintro b ⟨ht, hu⟩
      obtain ⟨c, le, yes⟩ := t.later_start u b ht hu
      exact Nat.le_trans (candidates.2 c yes) le

end Layout
