import Proofs.Choices

/-! A deterministic reader can request a different set of registers on each
path. A split refines the first unbound register and has at least one child.
The budget counts valuations, even when some give the same address. -/
namespace Assignments

variable {α : Type}

inductive Tree (α : Type) where
  | leaf (x : α)
  | split (first : Tree α) (rest : List (Tree α))

def leaves : Tree α → List α
  | .leaf x => [x]
  | .split t ts => leaves t ++ ts.flatMap leaves

theorem nonempty (t : Tree α) : 0 < (leaves t).length := by
  cases t with
  | leaf => simp [leaves]
  | split t ts =>
    have := nonempty t
    rw [leaves, List.length_append]
    omega

theorem lower (ts : List (Tree α)) : ts.length ≤ (ts.flatMap leaves).length := by
  induction ts with
  | nil => simp
  | cons t ts ih =>
    have := nonempty t
    simp only [List.length_cons, List.flatMap_cons, List.length_append]
    omega

private theorem appended (xs ys : List (Tree α)) :
    sizeOf (xs ++ ys) ≤ sizeOf xs + sizeOf ys := by
  induction xs with
  | nil => simp
  | cons x xs ih => simp_wf; omega

def run (budget : Nat) (done : List α) (pending : List (Tree α)) : Option (List α) :=
  if done.length + pending.length > budget then none
  else match pending with
    | [] => some done
    | .leaf x :: ts => run budget (done ++ [x]) ts
    | .split t more :: ts => run budget done (t :: (more ++ ts))
termination_by sizeOf pending
decreasing_by
  all_goals simp_wf
  have := appended more ts
  omega

def bounded (budget : Nat) (xs : List α) :=
  if xs.length ≤ budget then some xs else none

-- A rejected frontier already has more leaves than the budget permits.
-- A successful traversal returns every leaf, including equal results.
theorem run_exact (budget : Nat) (done : List α) (pending : List (Tree α)) :
    run budget done pending = bounded budget (done ++ pending.flatMap leaves) := by
  induction done, pending using run.induct budget with
  | case1 done pending over =>
    have := lower pending
    rw [run.eq_def, if_pos over, bounded, if_neg]
    simp only [List.length_append]
    omega
  | case2 done ok =>
    rw [run.eq_def, if_neg ok]
    simp [bounded, show done.length ≤ budget by simpa using ok]
  | case3 done x ts ok ih =>
    rw [run.eq_def, if_neg ok]
    simp [ih, leaves]
  | case4 done t more ts ok ih =>
    rw [run.eq_def, if_neg ok]
    simp [ih, leaves]

def pairs (xs ys : List Nat) (same : Bool) :=
  xs.flatMap fun x => (if same then [x] else ys).map fun y => (x, y)

theorem pairs_iff (xs ys : List Nat) (same : Bool) (x y : Nat) :
    (x, y) ∈ pairs xs ys same ↔ x ∈ xs ∧ (if same then y = x else y ∈ ys) := by
  cases same <;> simp [pairs, eq_comm]
  grind

theorem cost (xs ys : List Nat) (same : Bool) :
    (pairs xs ys same).length = xs.length * (if same then 1 else ys.length) := by
  induction xs with
  | nil => simp [pairs]
  | cons x xs ih =>
    unfold pairs at *
    cases same <;> simp [Nat.succ_mul] at * <;> omega

end Assignments
