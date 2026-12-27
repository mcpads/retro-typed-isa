/-! The write plan is a finite list of (offset, replacement) claims, obtained
by splitting each write into bytes. This model assumes that the original
bytes, region permissions and provenance have been checked separately. -/
namespace Image

abbrev Claims := List (Nat × Nat)

def admitted (orig : List Nat) (n : Nat) (xs : Claims) : Bool :=
  decide (xs.map Prod.fst).Nodup &&
  xs.all (fun p => decide (p.1 < n)) &&
  (List.range n).all (fun i => decide (i < orig.length ∨ i ∈ xs.map Prod.fst))

theorem admitted_iff (orig : List Nat) (n : Nat) (xs : Claims) :
    admitted orig n xs ↔
      (xs.map Prod.fst).Nodup ∧ (∀ p ∈ xs, p.1 < n) ∧
      ∀ i, orig.length ≤ i → i < n → i ∈ xs.map Prod.fst := by
  simp only [admitted, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true, List.mem_range]
  grind

-- A missing original byte must always be overridden in an admitted plan.
-- Even the choice of padding cannot affect the result.
def build (orig : List Nat) (n : Nat) (xs : Claims) (pad : Nat := 0) : List Nat :=
  (List.range n).map fun i => (xs.lookup i).getD (orig[i]?.getD pad)

def Audit (orig : List Nat) (n : Nat) (xs : Claims) (out : List Nat) :=
  out.length = n ∧
  (∀ p ∈ xs, out[p.1]? = some p.2) ∧
  ∀ i, i < n → i ∉ xs.map Prod.fst → out[i]? = orig[i]?

private theorem claimed {xs : Claims} {i v : Nat}
    (unique : (xs.map Prod.fst).Nodup) (has : (i, v) ∈ xs) : xs.lookup i = some v := by
  induction xs with
  | nil => simp at has
  | cons p xs ih =>
    obtain ⟨j, w⟩ := p
    simp only [List.map_cons, List.nodup_cons] at unique
    rcases List.mem_cons.mp has with h | h
    · cases h
      simp
    · have ne : i ≠ j := fun eq => unique.1 (eq ▸ List.mem_map.mpr ⟨(i,v), h, rfl⟩)
      simpa [List.lookup, show (i == j) = false from beq_eq_false_iff_ne.mpr ne] using ih unique.2 h

private theorem at_index (orig : List Nat) (n : Nat) (xs : Claims) (pad i : Nat)
    (h : i < n) :
    (build orig n xs pad)[i]? = some ((xs.lookup i).getD (orig[i]?.getD pad)) := by
  simp [build, h]

theorem built_passes {orig : List Nat} {n : Nat} {xs : Claims} (pad : Nat)
    (valid : admitted orig n xs) : Audit orig n xs (build orig n xs pad) := by
  obtain ⟨unique, fits, grows⟩ := (admitted_iff ..).mp valid
  refine ⟨by simp [build], ?_, ?_⟩
  · rintro ⟨i, v⟩ h
    rw [at_index _ _ _ _ _ (fits _ h)]
    simp [claimed unique h]
  · intro i h free
    have old : i < orig.length := Nat.lt_of_not_ge fun le => free (grows i le h)
    have miss : xs.lookup i = none := List.lookup_eq_none_iff.mpr fun p hp =>
      bne_iff_ne.mpr fun eq => free (List.mem_map.mpr ⟨p, hp, eq.symm⟩)
    rw [at_index _ _ _ _ _ h, miss, List.getElem?_eq_getElem old]
    rfl

theorem unique_image {orig a b : List Nat} {n : Nat} {xs : Claims}
    (ha : Audit orig n xs a) (hb : Audit orig n xs b) : a = b := by
  apply List.ext_getElem?; intro i
  by_cases inside : i < n
  · by_cases owned : i ∈ xs.map Prod.fst
    · obtain ⟨p, hp, rfl⟩ := List.mem_map.mp owned
      exact (ha.2.1 p hp).trans (hb.2.1 p hp).symm
    · exact (ha.2.2 i inside owned).trans (hb.2.2 i inside owned).symm
  · rw [List.getElem?_eq_none (ha.1 ▸ Nat.le_of_not_lt inside : a.length ≤ i),
        List.getElem?_eq_none (hb.1 ▸ Nat.le_of_not_lt inside : b.length ≤ i)]

theorem audit_iff {orig out : List Nat} {n : Nat} {xs : Claims} (pad : Nat)
    (valid : admitted orig n xs) : Audit orig n xs out ↔ out = build orig n xs pad :=
  ⟨fun h => unique_image h (built_passes pad valid), fun h => h.symm ▸ built_passes pad valid⟩

theorem corrupt {orig a b : List Nat} {n i : Nat} {xs : Claims}
    (ok : Audit orig n xs a) (diff : a[i]? ≠ b[i]?) : ¬ Audit orig n xs b :=
  fun h => diff (by rw [unique_image ok h])

theorem reordered {orig : List Nat} {n : Nat} {xs ys : Claims} (x y : Nat)
    (valid : admitted orig n xs) (perm : xs.Perm ys) :
    build orig n xs x = build orig n ys y := by
  have keys := perm.map Prod.fst
  obtain ⟨unique, fits, grows⟩ := (admitted_iff ..).mp valid
  have other := (admitted_iff orig n ys).mpr
    ⟨keys.nodup_iff.mp unique, fun p hp => fits p (perm.mem_iff.mpr hp),
      fun i le lt => keys.mem_iff.mp (grows i le lt)⟩
  obtain ⟨len, owned, free⟩ := built_passes y other
  exact unique_image (built_passes x valid)
    ⟨len, fun p hp => owned p (perm.mem_iff.mp hp),
      fun i lt miss => free i lt (fun h => miss (keys.mem_iff.mpr h))⟩

end Image
