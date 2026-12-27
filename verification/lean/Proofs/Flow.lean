import Proofs.Liveness

/-! Slot routing, a finite liveness instance and readiness of pending loads. -/
namespace Flow

-- The second component denotes a visit to the slot. Do not key this
-- decision by destination PC: two outcomes can share that PC.
def through (likely : Bool) (target fall : Nat) :=
  if likely then [target] else [target, fall]

def bypass (likely : Bool) (fall : Nat) :=
  if likely then [fall] else []

theorem routes (likely : Bool) (target fall : Nat) :
    ((through likely target fall).map (·, true)) ++
    ((bypass likely fall).map (·, false)) = [(target, true), (fall, !likely)] := by
  cases likely <;> rfl

-- Four words: BEQ/BEQL, its slot, and two ordinary instructions.
-- Node 4 is the external exit. Nodes 1..3 use a base-four encoding:
-- no effect, read, definite write, conditional write.
def branch (target flags : Nat) (likely outside : Bool) : Graph :=
  let op := fun i => if i = 0 then 0 else flags / 4^(i-1) % 4
  { successors := fun i => match i with
    | 0 => 1 :: bypass likely 2
    | 1 => through likely target 2
    | 2 => [3]
    | 3 => [4]
    | _ => []
    seed := fun i => if i = 4 then outside else i < 4 && op i == 1
    kill := fun i => i < 4 && op i == 2 }

private theorem supported_branch (target flags : Nat) (likely outside : Bool) :
    (branch target flags likely outside).supported (List.range 5) := by
  intro i off
  have bound : 5 ≤ i := Nat.le_of_not_lt (mt List.mem_range.mpr off)
  obtain ⟨k, rfl⟩ := Nat.exists_eq_add_of_le bound
  rw [Nat.add_comm]
  simp [branch, show k + 5 ≠ 4 by omega, show ¬(k + 5 < 4) by omega]

def branchLive (target flags : Nat) (likely outside : Bool) :=
  (branch target flags likely outside).iterate 5

theorem branchLive_iff (target flags : Nat) (likely outside : Bool) (i : Nat) :
    branchLive target flags likely outside i ↔ (branch target flags likely outside).Live i :=
  Graph.finite _ (List.range 5) (supported_branch target flags likely outside) i

-- Both outcomes pass through the slot to word 2. With no earlier
-- reads or kills the exit seed needs all five rounds to reach word 0.
theorem five_rounds_needed :
    (branch 2 0 false true).iterate 4 0 = false ∧ branchLive 2 0 false true 0 = true := by
  decide

-- Strict R3000A readiness for a pending T0. Only a complementary load
-- may use T0 as a late merge input. The address base is read earlier.
inductive Load where | word | left | right
  deriving DecidableEq

inductive Use where
  | independent | access | boundary | merge (side : Load) (usesAsBase : Bool)

def ready (p : Load) : Use → Bool
  | .independent => true
  | .access | .boundary => false
  | .merge side base => !base && decide ((p = .left ∧ side = .right) ∨
      (p = .right ∧ side = .left))

def allReady (ps : List Load) (us : List Use) :=
  ps.all fun p => us.all (ready p)

theorem across (ps : List Load) (us : List Use) :
    allReady ps us ↔ ∀ p ∈ ps, ∀ u ∈ us, ready p u := by
  simp [allReady]

theorem settled (ps : List Load) : allReady ps [.boundary] ↔ ps = [] := by
  cases ps <;> simp [allReady, ready]

theorem join (a b : List Load) (us : List Use) :
    allReady (a ++ b) us = (allReady a us && allReady b us) := by
  simp [allReady]

theorem opposite (ps : List Load) (p : Load) (h : p ≠ .word) :
    allReady ps [.merge p false] ↔ ∀ q ∈ ps, q ≠ .word ∧ q ≠ p := by
  rw [across]
  apply forall_congr'
  intro q
  cases p <;> cases q <;> simp [ready] at *

end Flow
