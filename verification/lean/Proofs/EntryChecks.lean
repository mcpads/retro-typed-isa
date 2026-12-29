/-! Independent obligations on a common image. Distinguish the entry
index from the PC. An approval names a complete exit, including that
index, so two starts at the same address still require two approvals. -/
namespace EntryChecks

variable {α : Type}

def failed (good : α → Bool) (xs : List α) : List Nat :=
  (xs.zipIdx.filter fun x => !good x.1).map Prod.snd

theorem failure_iff (good : α → Bool) (xs : List α) (i : Nat) :
    i ∈ failed good xs ↔ ∃ x, xs[i]? = some x ∧ good x = false := by
  simp only [failed, List.mem_map, List.mem_filter, Bool.not_eq_true']
  constructor
  · rintro ⟨⟨x, j⟩, ⟨hit, bad⟩, rfl⟩
    exact ⟨x, List.mem_zipIdx_iff_getElem?.mp hit, bad⟩
  · rintro ⟨x, hit, bad⟩
    exact ⟨(x,i), ⟨List.mem_zipIdx_iff_getElem?.mpr hit, bad⟩, rfl⟩

-- Remove one occurrence on every match. An unmatched or unused
-- declaration is an error, even if another declaration shares the PC.
def exactExits [DecidableEq α] : List α → List α → Bool
  | [], given => given.isEmpty
  | x :: xs, given => decide (x ∈ given) && exactExits xs (given.erase x)

theorem no_missing_or_extra [DecidableEq α] (needed given : List α)
    (ok : exactExits needed given = true) : needed.Perm given := by
  induction needed generalizing given with
  | nil => simpa [exactExits] using ok.symm
  | cons head tail ih =>
    simp only [exactExits, Bool.and_eq_true, decide_eq_true_eq] at ok
    exact (List.Perm.cons head (ih _ ok.2)).trans (List.perm_cons_erase ok.1).symm

-- Zilog LDIR from offsets 0..n-1 followed by a store at n.
def copy (reads writes n : Nat) : Bool :=
  (List.range n).all (fun j => decide (j < reads ∧ j < writes)) && decide (n < writes)

theorem extent (r w n : Nat) : copy r w n = true ↔ n ≤ r ∧ n+1 ≤ w := by
  simp only [copy, Bool.and_eq_true, List.all_eq_true, List.mem_range, decide_eq_true_eq]
  constructor
  · rintro ⟨every, last⟩
    by_cases h : r < n
    · exact absurd (every r h).1 (Nat.lt_irrefl r)
    · omega
  · rintro ⟨hr,hw⟩
    exact ⟨fun i hi => by omega, by omega⟩

end EntryChecks
