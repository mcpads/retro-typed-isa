import Proofs.Layout

/-! Project a byte interval back to indices. Distinguish a single common
byte from permission for an entire element. Keep the original index space. -/

namespace Layout

variable (t : Layout)

-- Saturating lower subtraction and checked upper subtraction.
def startsIn (lo hi : Nat) : Option Span :=
  let base := t.start t.first
  let lower := (lo - base + (t.stride - 1)) / t.stride
  let upper := min ((hi - base) / t.stride) (t.last - t.first)
  if h : base ≤ hi ∧ lower ≤ upper then
    some ⟨t.first + lower, t.first + upper, Nat.add_le_add_left h.2 _⟩
  else none

private theorem in_run (lo hi i : Nat) :
    (∃ r, t.startsIn lo hi = some r ∧ r.has i) ↔
    t.start t.first ≤ hi ∧ t.first ≤ i ∧
      (lo - t.start t.first + (t.stride - 1)) / t.stride ≤ i - t.first ∧
      i - t.first ≤ min ((hi - t.start t.first) / t.stride) (t.last - t.first) := by
  unfold startsIn
  dsimp only
  split <;> simp [Span.has]
  all_goals
    generalize (lo - t.start t.first + (t.stride - 1)) / t.stride = lower at *
    generalize min ((hi - t.start t.first) / t.stride) (t.last - t.first) = upper at *
    omega

theorem starts_iff (lo hi i : Nat) :
    (∃ r, t.startsIn lo hi = some r ∧ r.has i) ↔
      t.selected i ∧ lo ≤ t.start i ∧ t.start i ≤ hi := by
  rw [t.in_run, Nat.div_le_iff_le_mul t.step, Nat.le_min, Nat.le_div_iff_mul_le t.step]
  have order := t.ordered
  have step := t.step
  unfold selected
  by_cases ge : t.first ≤ i
  · have eq := t.start_add t.first (i - t.first)
    rw [show t.first + (i - t.first) = i by omega] at eq
    omega
  · omega

def overlapRun (r : Span) := t.startsIn (r.lo - (t.width - 1)) r.hi

def allowedRun (r : Span) :=
  if t.width - 1 ≤ r.hi then t.startsIn r.lo (r.hi - (t.width - 1)) else none

theorem overlap_iff (r : Span) (i : Nat) :
    (∃ run, t.overlapRun r = some run ∧ run.has i) ↔
      t.selected i ∧ ∃ b, (t.bytes i).has b ∧ r.has b := by
  rw [overlapRun, t.starts_iff]
  have := r.valid
  simp only [Span.has, bytes]
  constructor
  · rintro ⟨sel, _, _⟩
    exact ⟨sel, max (t.start i) r.lo, by omega⟩
  · rintro ⟨sel, b, _, _⟩
    exact ⟨sel, by omega⟩

theorem allowed_iff (r : Span) (i : Nat) :
    (∃ run, t.allowedRun r = some run ∧ run.has i) ↔
      t.selected i ∧ ∀ b, (t.bytes i).has b → r.has b := by
  have full : (∀ b, (t.bytes i).has b → r.has b) ↔
      r.lo ≤ t.start i ∧ t.start i + (t.width - 1) ≤ r.hi := by
    simp only [Span.has, bytes]
    exact ⟨fun h => ⟨(h (t.start i) (by omega)).1,
      (h (t.start i + (t.width - 1)) (by omega)).2⟩, by intros; omega⟩
  rw [full, allowedRun]
  split
  next h =>
    rw [t.starts_iff, Nat.le_sub_iff_add_le h]
  · simp
    omega

def firstOverlap (r : Span) := (t.overlapRun r).map Span.lo

theorem first_overlap (r : Span) :
    First (fun i => t.selected i ∧ ∃ b, (t.bytes i).has b ∧ r.has b)
      (t.firstOverlap r) := by
  refine First.congr ?_ (t.overlap_iff r)
  unfold firstOverlap
  cases h : t.overlapRun r with
  | none => simp [First]
  | some run =>
    simp [First]
    exact ⟨⟨Nat.le_refl _, run.valid⟩, fun _ h => h.1⟩

end Layout
