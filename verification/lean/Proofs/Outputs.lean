/-! A trace contains the whole stores on one path, already attributed to
disjoint destinations. The path checker rejects unexpected keys separately.
For a fixed key, keep the list of written values, including duplicates. -/
namespace Outputs

abbrev Path := List (Nat × Nat)

def values (key : Nat) (p : Path) :=
  (p.filter fun e => e.1 == key).map Prod.snd

def done (plan : List (Nat × Nat)) (paths : List Path) :=
  plan.all fun (k, v) => paths.all fun p => values k p == [v]

theorem done_iff (plan : List (Nat × Nat)) (paths : List Path) :
    done plan paths ↔ ∀ p ∈ paths, ∀ k v, (k,v) ∈ plan → values k p = [v] := by
  simp only [done, List.all_eq_true, beq_iff_eq]
  constructor
  · exact fun h p hp k v hk => h (k,v) hk p hp
  · rintro h ⟨k,v⟩ hk p hp
    exact h p hp k v hk

structure Facts where
  possible : Bool
  certain : Bool
  deriving DecidableEq

def summarize (k v : Nat) (ps : List Path) : Facts :=
  ⟨ps.any (fun p => !(values k p).isEmpty), ps.all (fun p => values k p == [v])⟩

def merge (a b : Facts) : Facts :=
  ⟨a.possible || b.possible, a.certain && b.certain⟩

theorem combined (k v : Nat) (a b : List Path) :
    merge (summarize k v a) (summarize k v b) = summarize k v (a ++ b) := by
  simp [merge, summarize]

theorem three_states (k v : Nat) (ps : List Path) (arrived : ps ≠ []) :
    (summarize k v ps).certain → (summarize k v ps).possible := by
  cases ps with
  | nil => contradiction
  | cons p ps =>
    simp [summarize]
    intro h _
    simp [h]

-- For a validated prefix each arrival has either no store or precisely
-- the requested store. Appending it on every path succeeds exactly when
-- no arrival has yet used the destination.
theorem append_iff (k v w : Nat) (ps : List Path) (arrived : ps ≠ []) :
    (∀ p ∈ ps, values k (p ++ [(k,w)]) = [v]) ↔
      (summarize k v ps).possible = false ∧ w = v := by
  simp [values, summarize, List.append_eq_singleton_iff]
  cases ps <;> simp_all
  grind

theorem other_unchanged (k i w : Nat) (p : Path) (other : i ≠ k) :
    values k (p ++ [(i,w)]) = values k p := by
  simp [values, other]

theorem mixed (k v : Nat) (a b : Path) (yes : values k a = [v]) (no : values k b = []) :
    ¬done [(k,v)] [a,b] ∧ ¬ (∀ p ∈ [a,b], values k (p ++ [(k,v)]) = [v]) := by
  rw [append_iff _ _ _ _ (by simp)]
  simp [done, summarize, yes, no]

end Outputs
