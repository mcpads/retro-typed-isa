/-! A projection is exact when every possible input gives the same
    masked result. The oracle compares whole results on a nonempty
    list of alternatives. It has no bit-fact representation. -/
namespace KnownBits

def project (m x : Nat) := x &&& m

def answer (m x : Nat) (others : List Nat) : Option Nat :=
  if others.all (fun y => project m y == project m x) then some (project m x)
  else none

theorem answer_iff (m x r : Nat) (others : List Nat) :
    answer m x others = some r ↔
      ∀ y ∈ x :: others, project m y = r := by
  simp only [answer, List.all_eq_true, beq_iff_eq, List.forall_mem_cons]
  split
  · rename_i all
    simp only [Option.some.injEq]
    exact ⟨fun eq => ⟨eq, fun y h => (all y h).trans eq⟩, And.left⟩
  · rename_i notAll
    exact ⟨by simp, fun ⟨eq, tail⟩ => False.elim
      (notAll (fun y h => (tail y h).trans eq.symm))⟩

-- The same result must hold separately on every additional arrival.
theorem joined (m x r : Nat) (xs ys : List Nat) :
    answer m x (xs ++ ys) = some r ↔
      answer m x xs = some r ∧ (∀ y ∈ ys, project m y = r) := by
  simp only [answer_iff, List.forall_mem_cons, List.forall_mem_append]
  exact (and_assoc).symm

-- Zero and the all-ones word already distinguish every nonzero
-- 32-bit mask after a call with no guarantee on this register.
theorem volatile (m : BitVec 32) (r : BitVec 32) :
    (∀ x : BitVec 32, x &&& m = r) ↔ m = 0 ∧ r = 0 := by
  constructor
  · intro all
    have z := all 0
    have o := all (BitVec.allOnes 32)
    rw [BitVec.allOnes_and] at o
    simp at z
    exact ⟨o.trans z.symm, z.symm⟩
  · rintro ⟨rfl, rfl⟩
    simp

end KnownBits
