import Std

/-! A stack observation is a suspended call chain ending at one local
depth. There is no algorithm or choice of traversal order in this
definition. A return record belongs to the suspended caller. -/
namespace NestedFrames

variable {Function : Type}
variable (localDepth : Function → Nat → Prop)
variable (call : Function → Function → Nat → Nat → Prop)

inductive Observation : Function → Nat → Prop
  | here {f x} (atDepth : localDepth f x) : Observation f x
  | deeper {f g live record x}
      (site : call f g live record)
      (tail : Observation g x) : Observation f (live + record + x)

structure Upper (bound : Function → Nat) : Prop where
  here : ∀ f x, localDepth f x → x ≤ bound f
  edge : ∀ f g d r, call f g d r → d + r + bound g ≤ bound f

theorem covers {bound : Function → Nat} (h : Upper localDepth call bound)
    {f x} (observed : Observation localDepth call f x) : x ≤ bound f := by
  induction observed with
  | here site => exact h.here _ _ site
  | deeper site _ ih =>
    exact Nat.le_trans (Nat.add_le_add_left ih _) (h.edge _ _ _ _ site)

-- A maximizing choice must be well founded. Without this a cycle of
-- zero-cost edges could appear to attain any positive value.
structure Attained (bound height : Function → Nat) : Prop where
  witness : ∀ f, localDepth f (bound f) ∨
    ∃ g d r, call f g d r ∧ height g < height f ∧ bound f = d + r + bound g

theorem realizes {bound height : Function → Nat} (h : Attained localDepth call bound height)
    (f : Function) : Observation localDepth call f (bound f) := by
  suffices ∀ n g, height g = n → Observation localDepth call g (bound g) from this _ f rfl
  intro n
  induction n using Nat.strongRecOn with
  | ind n ih =>
    intro g eq
    rcases h.witness g with here | ⟨t, d, r, site, lt, cost⟩
    · exact .here here
    · rw [cost]
      exact .deeper site (ih (height t) (eq ▸ lt) t rfl)

theorem least_bound {bound height : Function → Nat} (h : Upper localDepth call bound)
    (w : Attained localDepth call bound height) (f : Function) (budget : Nat) :
    bound f ≤ budget ↔ ∀ x, Observation localDepth call f x → x ≤ budget := by
  constructor
  · exact fun ok _ seen => Nat.le_trans (covers _ _ h seen) ok
  · exact fun safe => safe _ (realizes _ _ w f)

-- Alignment is a congruence obligation for all possible caller entries,
-- not an observation at one convenient address. Use downward coordinates.
theorem aligned_iff (caller callee live record : Nat) :
    (∀ start : Nat, caller ∣ start → callee ∣ start + (live + record)) ↔
      callee ∣ caller ∧ callee ∣ live + record := by
  constructor
  · intro h
    have atZero : callee ∣ live + record := by simpa using h 0 (Nat.dvd_zero _)
    exact ⟨(Nat.dvd_add_iff_left atZero).mpr (h caller (Nat.dvd_refl _)), atZero⟩
  · rintro ⟨frame, site⟩ _ start
    exact Nat.dvd_add (Nat.dvd_trans frame start) site

example : max 32 (8 + 4 + 24) = 36 := by decide
end NestedFrames
