import Proofs.Cardinality

/-! Only the finite refinement of a register is modeled. Absence of this
refinement leaves every value possible here. Other analyses can retain
independent facts such as a range or reaching definitions. -/

namespace Choices

-- reference/analysis/registers.md, Finite alternatives. Both the set
-- of distinct values and the assignment tree use this public limit.
def limit : Nat := 256

abbrev Values := Option (List Nat)

def possible (x : Nat) : Values → Prop
  | none => True
  | some xs => x ∈ xs

private def unique : List Nat → List Nat
  | [] => []
  | x :: xs => if x ∈ xs then unique xs else x :: unique xs

private theorem unique_mem (x : Nat) (xs : List Nat) : x ∈ unique xs ↔ x ∈ xs := by
  induction xs with
  | nil => simp [unique]
  | cons y ys ih =>
    rw [unique]
    split <;> simp only [List.mem_cons, ih] <;> grind only

private theorem unique_order (xs : List Nat) (h : xs.Pairwise (· ≤ ·)) :
    (unique xs).Pairwise (· < ·) := by
  induction xs with
  | nil => simp [unique]
  | cons y ys ih =>
    obtain ⟨head, tail⟩ := List.pairwise_cons.mp h
    rw [unique]
    split
    · exact ih tail
    next final =>
      rw [List.pairwise_cons]
      refine ⟨?_, ih tail⟩
      intro x hx
      have m := (unique_mem x ys).mp hx
      exact Nat.lt_of_le_of_ne (head x m) fun e => final (e.symm ▸ m)

def union (xs ys : List Nat) := unique (xs ++ ys).mergeSort

def join (budget : Nat) : Values → Values → Values
  | some xs, some ys =>
    let zs := union xs ys
    if zs.length ≤ budget then some zs else none
  | _, _ => none

theorem ordered_union (xs ys : List Nat) : (union xs ys).Pairwise (· < ·) := by
  apply unique_order
  have order := List.pairwise_mergeSort (le := fun a b : Nat => decide (a ≤ b))
    (by simp; intros; omega) (by simp; intros; omega) (xs ++ ys)
  simpa using order

private theorem union_nodup (xs ys : List Nat) : (union xs ys).Nodup :=
  (ordered_union xs ys).imp (fun h => Nat.ne_of_lt h)

-- A finite join is exactly the union, even when values arrive repeatedly.
theorem join_exact {budget : Nat} {a b : Values} {zs : List Nat}
    (h : join budget a b = some zs) :
    zs.Nodup ∧ zs.length ≤ budget ∧
      ∀ x, x ∈ zs ↔ possible x a ∨ possible x b := by
  cases a <;> cases b <;> simp only [join] at h
  all_goals try contradiction
  split at h
  next ok =>
    cases h
    refine ⟨union_nodup _ _, ok, ?_⟩
    simp [possible, union, unique_mem]
  · contradiction

theorem join_lost (budget : Nat) (a b : Values) :
    join budget a b = none ↔
      a = none ∨ b = none ∨ ∃ xs ys, a = some xs ∧ b = some ys ∧
        budget < (union xs ys).length := by
  cases a <;> cases b <;> simp [join]

-- Every arriving possibility survives, including at an over-budget join.
theorem join_sound (budget x : Nat) (a b : Values) :
    possible x a ∨ possible x b → possible x (join budget a b) := by
  cases h : join budget a b with
  | none => exact fun _ => trivial
  | some zs => exact ((join_exact h).2.2 x).mpr

theorem masked_sound {w : Nat} (budget : Nat) (m x : BitVec w) :
    possible (x &&& m).toNat (Mask.bounded budget m) := by
  rw [Mask.bounded]
  split
  · rw [possible, Mask.exact_values, ← BitVec.toNat_and, BitVec.and_assoc, BitVec.and_self]
  · trivial

-- If both predecessor sets are finite, charge their distinct union once.
theorem distinct_cost (xs ys zs : List Nat)
    (clean : zs.Nodup) (complete : ∀ x, x ∈ zs ↔ x ∈ xs ∨ x ∈ ys) :
    (union xs ys).length = zs.length := by
  have lhs : (union xs ys).Nodup := union_nodup _ _
  apply List.Perm.length_eq
  apply List.perm_iff_count.mpr
  intro x
  rw [lhs.count, clean.count]
  simp only [complete, union, unique_mem, List.mem_mergeSort, List.mem_append]

end Choices
