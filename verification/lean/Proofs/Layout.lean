import Proofs.First

/-! Inclusive indices in an unbounded byte space. Apply `fits_iff` with
limit = 2^32 before projecting onto machine addresses. Alignment constraints
apply to starts only, including when the width exceeds the alignment. -/

structure Span where
  lo : Nat
  hi : Nat
  valid : lo ≤ hi
  deriving Repr, DecidableEq

def Span.has (r : Span) (b : Nat) : Prop := r.lo ≤ b ∧ b ≤ r.hi

structure Layout where
  base : Nat
  first : Nat
  last : Nat
  stride : Nat
  width : Nat
  ordered : first ≤ last
  step : 0 < stride
  nonempty : 0 < width
  deriving Repr

namespace Layout

variable (t : Layout)

def selected (i : Nat) : Prop := t.first ≤ i ∧ i ≤ t.last

def start (i : Nat) := t.base + i * t.stride

def bytes (i : Nat) : Span := ⟨t.start i, t.start i + (t.width - 1), by omega⟩

theorem start_add (i n : Nat) :
    t.start (i + n) = t.start i + n * t.stride := by
  simp [start, Nat.add_mul, Nat.add_assoc]

theorem monotone {i j : Nat} (h : i ≤ j) : t.start i ≤ t.start j :=
  Nat.add_le_add_left (Nat.mul_le_mul_right _ h) _

theorem byte_iff (i b : Nat) :
    (t.bytes i).has b ↔ ∃ j, j < t.width ∧ b = t.start i + j := by
  have := t.nonempty
  simp only [Span.has, bytes]
  constructor
  · intro h
    exact ⟨b - t.start i, by omega, by omega⟩
  · rintro ⟨j, _, rfl⟩
    omega

-- The highest byte bounds every intermediate checked product and sum.
theorem fits_iff (limit : Nat) :
    (t.bytes t.last).hi < limit ↔
    ∀ i, t.selected i → i * t.stride < limit ∧ t.start i < limit ∧
      ∀ j, j < t.width → t.start i + j < limit := by
  have := t.nonempty
  simp only [bytes]
  constructor
  · intro h i hi
    have le := t.monotone hi.2
    have prod : i * t.stride ≤ t.start i := Nat.le_add_left _ _
    exact ⟨by omega, by omega, by intros; omega⟩
  · intro all
    exact (all t.last ⟨t.ordered, Nat.le_refl _⟩).2.2 (t.width - 1) (by omega)

def unaligned (a : Nat) : Option Nat :=
  if t.start t.first % a != 0 then some t.first
  else if t.first < t.last ∧ t.stride % a ≠ 0 then some (t.first + 1)
  else none

-- The singleton case never requires an aligned stride.
theorem first_unaligned (a : Nat) :
    First (fun i => t.selected i ∧ ¬ a ∣ t.start i) (t.unaligned a) := by
  have order := t.ordered
  unfold unaligned
  split
  next bad =>
    have h : ¬a ∣ t.start t.first := by simpa [Nat.dvd_iff_mod_eq_zero] using bad
    exact ⟨⟨⟨Nat.le_refl _, order⟩, h⟩, fun _ h => h.1.1⟩
  next ok =>
    have base : a ∣ t.start t.first := by simpa [Nat.dvd_iff_mod_eq_zero] using ok
    split
    next bad =>
      have rejected : ¬a ∣ t.start (t.first + 1) := by
        rw [t.start_add, Nat.one_mul, ← Nat.dvd_add_iff_right base]
        exact fun hd => bad.2 (Nat.mod_eq_zero_of_dvd hd)
      refine ⟨⟨⟨by omega, by omega⟩, rejected⟩, ?_⟩
      rintro i ⟨⟨_, _⟩, no⟩
      have : i ≠ t.first := fun e => no (e.symm ▸ base)
      omega
    next good =>
      rintro i ⟨⟨_, _⟩, no⟩
      by_cases single : t.first = t.last
      · exact no (by rwa [show i = t.first by omega])
      have aligned : a ∣ t.stride := Nat.dvd_of_mod_eq_zero (by omega)
      have hs := t.start_add t.first (i - t.first)
      rw [show t.first + (i - t.first) = i by omega] at hs
      exact no (hs.symm ▸ Nat.dvd_add base (Nat.dvd_mul_left_of_dvd aligned _))

end Layout
