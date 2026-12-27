import Proofs.Mask

/-! Each set bit doubles the number of possible results. Use an independent
low-bit split to count the distinct words visited by the predecessor walk. -/

namespace Mask

def ones (m : Nat) : Nat :=
  if m = 0 then 0 else ones (m / 2) + m % 2
termination_by m

private def byBits (m : Nat) : List Nat :=
  if m = 0 then [0]
  else
    let xs := byBits (m / 2)
    let even := xs.map (fun i => 2 * i)
    if m % 2 = 1 then even ++ xs.map (fun i => 2 * i + 1)
    else even
termination_by m

private theorem bit_split (m y : Nat) :
    y &&& m = y ↔ y / 2 &&& (m / 2) = y / 2 ∧ (y % 2 = 1 → m % 2 = 1) := by
  have high := Nat.and_div_two (a := y) (b := m)
  have low := Nat.and_mod_two_eq_one (a := y) (b := m)
  omega

private theorem bits_spec (m y : Nat) : y ∈ byBits m ↔ y &&& m = y := by
  rw [byBits]
  split
  next zero => simp [zero, eq_comm]
  next nonzero =>
    rw [bit_split, ← bits_spec (m / 2) (y / 2)]
    dsimp only
    have even : (∃ x ∈ byBits (m / 2), 2 * x = y) ↔
        y / 2 ∈ byBits (m / 2) ∧ y % 2 = 0 := by
      constructor
      · rintro ⟨x, hx, eq⟩
        exact ⟨by rwa [show y / 2 = x by omega], by omega⟩
      · rintro ⟨hx, eq⟩
        exact ⟨y / 2, hx, by omega⟩
    have odd : (∃ x ∈ byBits (m / 2), 2 * x + 1 = y) ↔
        y / 2 ∈ byBits (m / 2) ∧ y % 2 = 1 := by
      constructor
      · rintro ⟨x, hx, eq⟩
        exact ⟨by rwa [show y / 2 = x by omega], by omega⟩
      · rintro ⟨hx, eq⟩
        exact ⟨y / 2, hx, by omega⟩
    split
    · simp only [List.mem_append, List.mem_map, even, odd]
      by_cases h : y / 2 ∈ byBits (m / 2) <;> simp [h] <;> omega
    · rw [List.mem_map, even]
      by_cases h : y / 2 ∈ byBits (m / 2) <;> simp [h] <;> omega
termination_by m

private theorem bits_distinct (m : Nat) : (byBits m).Nodup := by
  rw [byBits]
  split
  · simp
  · have ih := bits_distinct (m / 2)
    have distinct (b : Nat) : ((byBits (m / 2)).map (fun i => 2 * i + b)).Nodup := by
      rw [List.nodup_iff_pairwise_ne, List.pairwise_map]
      exact (List.nodup_iff_pairwise_ne.mp ih).imp (by intros; omega)
    dsimp only
    split
    · refine List.nodup_append.mpr ⟨distinct 0, distinct 1, ?_⟩
      intro a ha b hb
      obtain ⟨_, _, _⟩ := List.mem_map.mp ha
      obtain ⟨_, _, _⟩ := List.mem_map.mp hb
      omega
    · exact distinct 0
termination_by m

private theorem bits_length (m : Nat) : (byBits m).length = 2 ^ ones m := by
  rw [byBits, ones]
  split
  · simp
  · have ih := bits_length (m / 2)
    dsimp only
    split
    next odd => simp [ih, odd, Nat.pow_succ, Nat.mul_two]
    next even => simp [ih, show m % 2 = 0 by omega]
termination_by m

theorem decreasing {w : Nat} (m n : BitVec w) (h : n &&& m = n) :
    ((walk m n h).map BitVec.toNat).Pairwise (· > ·) := by
  rw [walk]
  split
  next nz =>
    have step := next_spec m n nz h
    rw [List.map_cons, List.pairwise_cons]
    refine ⟨?_, decreasing m (next m n) step.1⟩
    intro y member
    obtain ⟨z, hz, rfl⟩ := List.mem_map.mp member
    exact Nat.lt_of_le_of_lt ((walk_spec ..).mp hz).2 step.2.1
  · simp
termination_by n.toNat
decreasing_by exact (next_spec m n (by assumption) h).2.1

def values {w : Nat} (m : BitVec w) :=
  ((walk m m BitVec.and_self).map BitVec.toNat).reverse

theorem exact_values {w : Nat} (m : BitVec w) (y : Nat) :
    y ∈ values m ↔ y &&& m.toNat = y := by
  rw [values, List.mem_reverse, List.mem_map]
  constructor
  · rintro ⟨x, hx, rfl⟩
    rw [← BitVec.toNat_and, ((walk_spec ..).mp hx).1]
  · intro h
    have lt : y < 2 ^ w := Nat.lt_of_le_of_lt (by rw [← h]; exact Nat.and_le_right) m.isLt
    have eq := BitVec.toNat_ofNat y w |>.trans (Nat.mod_eq_of_lt lt)
    refine ⟨BitVec.ofNat w y, (full_image ..).mpr ?_, eq⟩
    exact ⟨BitVec.ofNat w y, BitVec.toNat_inj.mp (by rw [BitVec.toNat_and, eq, h])⟩

theorem ascending {w : Nat} (m : BitVec w) : (values m).Pairwise (· < ·) := by
  rw [values, List.pairwise_reverse]
  exact decreasing m m BitVec.and_self

theorem cardinality {w : Nat} (m : BitVec w) : (values m).length = 2 ^ ones m.toNat := by
  have nodup : (values m).Nodup :=
    (ascending m).imp (fun h => Nat.ne_of_lt h)
  have same : (values m).Perm (byBits m.toNat) := by
    apply List.perm_iff_count.mpr
    intro y
    simp only [nodup.count, (bits_distinct _).count, exact_values, bits_spec]
  exact same.length_eq.trans (bits_length _)

-- The Rust limit test compares count_ones() with ilog2(budget).
theorem fits_budget {w : Nat} (m : BitVec w) {budget : Nat} (positive : budget ≠ 0) :
    ones m.toNat ≤ budget.log2 ↔ (values m).length ≤ budget := by
  rw [Nat.le_log2 positive, cardinality]

-- Only unrestricted AND is covered. Refinement by a narrower source can
-- admit more masks. Avoid allocating the full image on an over-budget input.
def bounded {w : Nat} (budget : Nat) (m : BitVec w) : Option (List Nat) :=
  if 2 ^ ones m.toNat ≤ budget then some (values m) else none

theorem budget_iff {w : Nat} (budget : Nat) (m : BitVec w) :
    bounded budget m = if (values m).length ≤ budget then some (values m) else none := by
  rw [bounded, cardinality]

end Mask
