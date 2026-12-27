import Std

/-! Frame evidence uses the opposite join from possible register values.
An entry identity or private save must agree on both paths. Coordinates
count down from entry SP and a slot occupies (high - size, high]. -/

namespace Frame

variable {α : Type} [DecidableEq α]

def common (a b : Option α) : Option α := if a = b then a else none

theorem common_iff (a b : Option α) (v : α) :
    common a b = some v ↔ a = some v ∧ b = some v := by
  unfold common
  split <;> grind only

-- Model each key in a common register or private-save domain. At a save
-- key the fact includes both width and provenance. Depth mismatch rejects
-- the join rather than returning a frame with an arbitrary stack pointer.
structure State (key α : Type) where
  depth : Nat
  facts : key → Option α

def join {key : Type} (a b : State key α) : Option (State key α) :=
  if a.depth = b.depth then
    some ⟨a.depth, fun k => common (a.facts k) (b.facts k)⟩
  else none

theorem join_iff {key : Type} (a b out : State key α) :
    join a b = some out ↔
      a.depth = b.depth ∧ out.depth = a.depth ∧
      ∀ k v, out.facts k = some v ↔ a.facts k = some v ∧ b.facts k = some v := by
  constructor
  · intro eq
    unfold join at eq
    split at eq
    next same =>
      cases eq
      exact ⟨same, rfl, fun k v => common_iff _ _ _⟩
    · contradiction
  · rintro ⟨same, depth, agrees⟩
    have facts : out.facts = fun k => common (a.facts k) (b.facts k) := by
      funext k
      have eq : ∀ v, out.facts k = some v ↔ common (a.facts k) (b.facts k) = some v :=
        fun v => (agrees k v).trans (common_iff _ _ _).symm
      exact Option.ext eq
    cases out
    simp_all [join]

structure Slot where
  high : Nat
  size : Nat
  nonempty : 0 < size
  fits : size ≤ high

def Slot.has (s : Slot) (byte : Nat) : Prop :=
  s.high - s.size < byte ∧ byte ≤ s.high

-- The key check rules out underflow in both subtractions.
theorem key_iff (depth offset size : Nat) :
    offset ≤ depth ∧ 0 < size ∧ size ≤ depth - offset ↔
      0 < size ∧ offset + size ≤ depth := by omega

theorem keep_iff (saved write : Slot) :
    (saved.high ≤ write.high - write.size ∨ write.high ≤ saved.high - saved.size) ↔
      ¬∃ b, saved.has b ∧ write.has b := by
  have := saved.nonempty
  have := saved.fits
  have := write.nonempty
  have := write.fits
  unfold Slot.has
  constructor
  · rintro h ⟨b, _⟩
    omega
  · intro free
    apply Classical.byContradiction
    intro overlap
    exact free ⟨min saved.high write.high, by omega⟩

theorem release_iff (saved : Slot) (newDepth : Nat) :
    saved.high ≤ newDepth ↔ ∀ b, saved.has b → b ≤ newDepth := by
  have := saved.nonempty
  have := saved.fits
  unfold Slot.has
  exact ⟨by intros; omega, fun h => h saved.high (by omega)⟩

end Frame
