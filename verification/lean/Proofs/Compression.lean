import Proofs.Policy
import Proofs.Choices

/-! A compression witness is specific to one source, direction and positive
width. Only starts are deduplicated. The extent alone cannot replace them. -/
namespace Compression

def regular (step : Nat) : List Nat → Bool
  | x :: y :: ys => x + step == y && regular step (y :: ys)
  | _ => true

theorem positions (x step : Nat) (xs : List Nat) (ok : regular step (x :: xs)) (y : Nat) :
    y ∈ x :: xs ↔ ∃ i, i ≤ xs.length ∧ y = x + i * step := by
  induction xs generalizing x with
  | nil => simp
  | cons z zs ih =>
    simp only [regular, Bool.and_eq_true, beq_iff_eq] at ok
    rw [List.mem_cons, ih z ok.2]
    constructor
    · rintro (rfl | ⟨i, bound, rfl⟩)
      · exact ⟨0, Nat.zero_le _, by simp⟩
      · refine ⟨i+1, by simp [bound], ?_⟩
        rw [← ok.1, Nat.succ_mul, Nat.add_assoc, Nat.add_comm step]
    · rintro ⟨_ | i, bound, rfl⟩
      · left; simp
      · right
        refine ⟨i, by simpa using bound, ?_⟩
        rw [← ok.1, Nat.succ_mul, Nat.add_assoc, Nat.add_comm step]

-- This is the list inspected by the constant-difference test.
def starts (raw : List Nat) := Choices.union raw []

theorem represents (raw : List Nat) (t : Layout) (rest : List Nat)
    (indices : t.first = 0 ∧ t.last = rest.length)
    (head : starts raw = t.base :: rest) (ok : regular t.stride (starts raw)) (a : Nat) :
    a ∈ raw ↔ ∃ i, t.selected i ∧ a = t.start i := by
  have mem : a ∈ starts raw ↔ a ∈ raw := by
    have known : Choices.join (starts raw).length (some raw) (some []) = some (starts raw) := by
      simp [Choices.join, starts]
    simpa [Choices.possible] using (Choices.join_exact known).2.2 a
  rw [← mem, head]
  rw [head] at ok
  simpa [Layout.selected, Layout.start, indices.1, indices.2] using
    positions t.base t.stride rest ok a

def safe (allowed blocked : List Span) (width start : Nat) : Prop :=
  (∃ area ∈ allowed, ∀ b, start ≤ b ∧ b < start + width → area.has b) ∧
  ¬∃ area ∈ blocked, ∃ b, (start ≤ b ∧ b < start + width) ∧ area.has b

theorem equivalent (raw : List Nat) (t : Layout) (allowed blocked : List Span)
    (exactStarts : ∀ a, a ∈ raw ↔ ∃ i, t.selected i ∧ a = t.start i) :
    t.checkStrided allowed blocked = none ↔ ∀ a ∈ raw, safe allowed blocked t.width a := by
  have domain (i b : Nat) :
      (t.bytes i).has b ↔ t.start i ≤ b ∧ b < t.start i + t.width := by
    rw [Layout.byte_iff]
    constructor
    · rintro ⟨j, lt, rfl⟩; omega
    · intro h; exact ⟨b - t.start i, by omega, by omega⟩
  have bad (i : Nat) : (t.check allowed blocked i).isSome ↔
      ¬safe allowed blocked t.width (t.start i) := by
    rw [Layout.rejected_iff]
    simp only [Layout.permitted, Layout.blockedAt, domain, safe]
    grind only
  have first := t.first_violation allowed blocked
  unfold Layout.checkStrided
  cases eq : t.firstViolation allowed blocked with
  | none =>
    rw [eq] at first
    refine iff_of_true rfl ?_
    intro a inRaw
    obtain ⟨i, hi, rfl⟩ := (exactStarts a).mp inRaw
    exact Classical.byContradiction fun h => first i ⟨hi, (bad i).mpr h⟩
  | some i =>
    rw [eq] at first
    have hit := first.1.2
    refine iff_of_false ?_ fun h => (bad i).mp hit (h _ ((exactStarts _).mpr ⟨i, first.1.1, rfl⟩))
    cases ec : t.check allowed blocked i with
    | none => simp [ec] at hit
    | some e =>
      change (t.check allowed blocked i).map (i, ·) ≠ none
      simp [ec]

end Compression
