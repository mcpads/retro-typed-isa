import Proofs.First
import Proofs.Hits

/-! Binary search for the shortest prefix with a hit. Each recursive
step preserves one empty prefix and one nonempty prefix. -/

namespace Floor

private def locate (seen : Nat → Bool) (lo hi : Nat) : Nat :=
  if lo + 1 < hi then
    let mid := (lo + hi) / 2
    if seen mid then locate seen lo mid else locate seen mid hi
  else hi - 1
termination_by hi - lo
decreasing_by all_goals omega

private theorem locate_spec (seen : Nat → Bool) (p : Nat → Prop)
    (spec : ∀ n, seen n ↔ ∃ i < n, p i) (lo hi : Nat)
    (empty : ¬∃ i < lo, p i) (found : ∃ i < hi, p i) :
    let result := locate seen lo hi
    result < hi ∧ p result ∧ ∀ i, p i → result ≤ i := by
  rw [locate]
  dsimp only
  split
  · split
    next yes =>
      have s := locate_spec seen p spec lo _ empty ((spec _).mp yes)
      exact ⟨Nat.lt_trans s.1 (by omega), s.2⟩
    next no => exact locate_spec seen p spec _ hi (mt (spec _).mpr no) found
  next done =>
    obtain ⟨j, hj, h⟩ := found
    have least (i : Nat) (ok : p i) : hi - 1 ≤ i := by
      have : ¬i < lo := fun lt => empty ⟨i, lt, ok⟩
      omega
    have eq : hi - 1 = j := by have := least j h; omega
    exact ⟨by omega, eq.symm ▸ h, least⟩
termination_by hi - lo
decreasing_by all_goals omega

-- When the next step moves by whole periods, the first miss in the other
-- table implies a miss for every remaining start, including overlapping fields.
theorem same_phase (offset step period width : Nat) (whole : period ∣ step)
    (miss : width ≤ offset % period) (i : Nat) :
    width ≤ (offset + i * step) % period := by
  rwa [Nat.add_mod, Nat.mod_eq_zero_of_dvd (Nat.dvd_mul_left_of_dvd whole i),
    Nat.add_zero, Nat.mod_mod]

def search (n p a b width : Nat) : Option Nat :=
  if b % p < width then some 0
  else if p ∣ a then none
  else
    let seen := fun k => hits k p a b width
    if seen n then some (locate seen 1 n) else none

theorem search_spec (n p a b width : Nat) (hn : 0 < n) (hp : 0 < p) (hw : 0 < width) :
    First (fun i => i < n ∧ hit p a b width i) (search n p a b width) := by
  unfold search
  split
  next zero => exact ⟨⟨hn, by simpa [hit] using zero⟩, fun _ _ => Nat.zero_le _⟩
  next miss =>
    split
    next whole =>
      intro i inside
      apply Nat.not_lt_of_ge (same_phase b a p width whole (Nat.le_of_not_lt miss) i)
      simpa only [hit, Nat.add_comm] using inside.2
    have le : width ≤ p := by have := Nat.mod_lt b hp; omega
    have empty : ¬∃ i < 1, hit p a b width i := by
      rintro ⟨i, lt, yes⟩
      exact miss (by simpa [hit, Nat.eq_zero_of_le_zero (show i ≤ 0 by omega)] using yes)
    have spec := fun k => hits_iff k p a b width hw le
    dsimp only
    split
    next yes =>
      have s := locate_spec _ _ spec 1 n empty ((spec n).mp yes)
      exact ⟨⟨s.1, s.2.1⟩, fun i h => s.2.2 i h.2⟩
    next no => exact fun i h => no ((spec n).mpr ⟨i, h⟩)

end Floor
