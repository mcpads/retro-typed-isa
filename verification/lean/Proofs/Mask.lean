import Std

/-! A finite mask denotes the image of an unrestricted input under AND.
The executable enumeration in `choices::Tracked::refine` uses a strictly
decreasing predecessor. Its specification quantifies over inputs directly. -/

namespace Mask

-- Every feasible smaller integer is below the predecessor.
private theorem maximal (m n y : Nat) (hn : n &&& m = n) (hy : y &&& m = y)
    (lt : y < n) : y ≤ (n - 1) &&& m := by
  induction n using Nat.strongRecOn generalizing m y with
  | ind n ih =>
    have hn' := congrArg (fun a : Nat => a / 2) hn
    have hy' := congrArg (fun a : Nat => a / 2) hy
    simp only [Nat.and_div_two] at hn' hy'
    have half := Nat.and_div_two (a := n - 1) (b := m)
    by_cases odd : n % 2 = 1
    · rw [show (n - 1) / 2 = n / 2 by omega, hn'] at half
      omega
    · rw [show (n - 1) / 2 = n / 2 - 1 by omega] at half
      have upper := ih (n / 2) (by omega) (m / 2) (y / 2) hn' hy' (by omega)
      have bit : y % 2 = 1 → ((n - 1) &&& m) % 2 = 1 := by
        intro last
        have both := Nat.and_mod_two_eq_one.mp (show (y &&& m) % 2 = 1 by rw [hy, last])
        exact Nat.and_mod_two_eq_one.mpr ⟨by omega, both.2⟩
      omega

theorem mask_image {w : Nat} (m y : BitVec w) :
    (∃ x : BitVec w, x &&& m = y) ↔ y &&& m = y := by
  constructor
  · rintro ⟨x, rfl⟩
    rw [BitVec.and_assoc, BitVec.and_self]
  · exact fun h => ⟨y, h⟩

def next {w : Nat} (m n : BitVec w) : BitVec w := (n - 1) &&& m

theorem next_spec {w : Nat} (m n : BitVec w) (hn : n ≠ 0) (h : n &&& m = n) :
    next m n &&& m = next m n ∧ next m n < n ∧
    ∀ y : BitVec w, y &&& m = y → y < n → y ≤ next m n := by
  have nonzero : n.toNat ≠ 0 := fun z => hn (BitVec.toNat_inj.mp z)
  have hw : 0 < w := by
    have h' := n.isLt
    by_cases hw : w = 0
    · have : 2 ^ w = (1 : Nat) := by simp [hw]
      omega
    · omega
  have one : (1 : BitVec w).toNat = 1 := BitVec.toNat_one hw
  have le : (1 : BitVec w) ≤ n := by rw [BitVec.le_def, one]; omega
  unfold next
  refine ⟨by rw [BitVec.and_assoc, BitVec.and_self], ?_, ?_⟩
  · rw [BitVec.lt_def, BitVec.toNat_and, BitVec.toNat_sub_of_le le, one]
    exact Nat.lt_of_le_of_lt Nat.and_le_left (by omega)
  · intro y hy lt
    rw [BitVec.le_def, BitVec.toNat_and, BitVec.toNat_sub_of_le le, one]
    exact maximal _ _ _ (by rw [← BitVec.toNat_and, h]) (by rw [← BitVec.toNat_and, hy]) lt


-- Mathematical iteration for submasks. The proof argument is erased.
def walk {w : Nat} (m n : BitVec w) (h : n &&& m = n) : List (BitVec w) :=
  if nz : n ≠ 0 then
    n :: walk m (next m n) (next_spec m n nz h).1
  else
    [n]
termination_by n.toNat
decreasing_by exact (next_spec m n nz h).2.1

theorem walk_spec {w : Nat} (m n y : BitVec w) (h : n &&& m = n) :
    y ∈ walk m n h ↔ y &&& m = y ∧ y ≤ n := by
  rw [walk]
  split
  next nz =>
    have step := next_spec m n nz h
    rw [List.mem_cons, walk_spec m (next m n) y step.1]
    constructor
    · rintro (rfl | ⟨hy, le⟩)
      · exact ⟨h, Nat.le_refl _⟩
      · exact ⟨hy, Nat.le_trans le (Nat.le_of_lt step.2.1)⟩
    · rintro ⟨hy, le⟩
      by_cases e : y = n
      · exact Or.inl e
      · have lt : y < n := Nat.lt_of_le_of_ne le (fun eq => e (BitVec.toNat_inj.mp eq))
        exact Or.inr ⟨hy, step.2.2 y hy lt⟩
  next z =>
    have e : n = 0 := by simpa using z
    subst n
    simp only [List.mem_singleton]
    constructor
    · rintro rfl
      exact ⟨h, Nat.le_refl _⟩
    · intro r
      exact BitVec.toNat_inj.mp (Nat.eq_zero_of_le_zero r.2)
termination_by n.toNat
decreasing_by exact (next_spec m n (by assumption) h).2.1

-- The output set, starting at the mask, equals the image of AND.
theorem full_image {w : Nat} (m y : BitVec w) :
    y ∈ walk m m BitVec.and_self ↔ ∃ x : BitVec w, x &&& m = y := by
  rw [walk_spec, mask_image]
  exact ⟨And.left, fun h => ⟨h, by
    rw [BitVec.le_def, ← h, BitVec.toNat_and]
    exact Nat.and_le_right⟩⟩

end Mask
