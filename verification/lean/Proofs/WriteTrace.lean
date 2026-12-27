import Proofs.Outputs

/-! A fixed plan and already validated arrivals. A suffix lists every
subsequent write, in order, on their common continuation. -/
namespace Outputs

-- Check actual stores on each path, without selecting any diagnostic.
def admits (plan : Path) (ps : List Path) (suffix : Path) : Bool :=
  suffix.all plan.contains && done plan (ps.map (· ++ suffix))

private def repeated (ps : List Path) (k : Nat) : Bool :=
  ps.any fun p => !(values k p).isEmpty

theorem admits_cons (plan : Path) (ps : List Path) (k v : Nat) (tail : Path) :
    admits plan ps ((k,v) :: tail) ↔
      plan.contains (k,v) ∧ repeated ps k = false ∧
      admits plan (ps.map (· ++ [(k,v)])) tail := by
  simp only [admits, List.all_cons, Bool.and_eq_true, List.map_map, Function.comp_def,
    List.append_assoc, List.cons_append, List.nil_append]
  refine ⟨fun ⟨⟨ok, rest⟩, complete⟩ => ⟨ok, ?_, rest, complete⟩,
    fun ⟨ok, _, rest, complete⟩ => ⟨⟨ok, rest⟩, complete⟩⟩
  simp only [repeated, List.any_eq_false]
  intro p hp
  have h := (done_iff _ _).mp complete _ (List.mem_map_of_mem hp) k v
    (List.contains_iff_mem.mp ok)
  simp [values, List.append_eq_singleton_iff] at h ⊢
  exact fun x hx => h.1 k x hx rfl

inductive Problem where
  | missing | unexpected | repeated | wrong
  deriving DecidableEq

-- Diagnostic priority is observable when an event is both repeated
-- and wrong. The comparison uses repeat-first for RequiredWrites.
def diagnose (valueFirst : Bool) (plan : Path) (ps : List Path) : Path → Option Problem
  | [] => if done plan ps then none else some .missing
  | (k, v) :: tail =>
    if !plan.any (fun item => item.1 == k) then some .unexpected
    else if valueFirst && !plan.contains (k,v) then some .wrong
    else if repeated ps k then some .repeated
    else if !plan.contains (k,v) then some .wrong
    else diagnose valueFirst plan (ps.map (· ++ [(k,v)])) tail

-- Both error orders must agree with the independent path criterion
-- for every suffix, including when earlier stores occurred on just one arm.
theorem diagnose_iff (valueFirst : Bool) (plan : Path) (ps : List Path) (suffix : Path) :
    diagnose valueFirst plan ps suffix = none ↔ admits plan ps suffix := by
  induction suffix generalizing ps with
  | nil => simp [diagnose, admits]
  | cons event tail ih =>
    obtain ⟨k,v⟩ := event
    rw [admits_cons, diagnose]
    by_cases valid : (k,v) ∈ plan
    · have known : plan.any (fun item => item.1 == k) = true :=
        List.any_eq_true.mpr ⟨(k,v), valid, by simp⟩
      cases repeated ps k <;> simp [known, valid, ih]
    · simp [valid]
      grind

end Outputs
