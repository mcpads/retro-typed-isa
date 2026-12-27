/-! reference/hooks.md. Compare a full entry point with the architectural
entry, but use physical identities to decide which bytes are occupied.
The input inventory and both mappings are supplied by the caller. -/
namespace Replacement

variable {P K : Type} [DecidableEq P] [DecidableEq K]

def permits (key : P → K) (occupied : List K) (first : P) (targets : List P) :=
  targets.all fun p => p == first || !occupied.contains (key p)

theorem permits_iff (key : P → K) (occupied : List K) (first : P) (targets : List P) :
    permits key occupied first targets = true ↔
    ∀ p ∈ targets, key p ∈ occupied → p = first := by
  simp [permits, List.all_eq_true]
  grind

theorem mirror (key : P → K) (occupied : List K) (first other : P)
    (targets : List P) (hit : other ∈ targets) (distinct : other ≠ first)
    (same : key other = key first) (start : key first ∈ occupied) :
    permits key occupied first targets = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  exact distinct ((permits_iff ..).mp ok other hit (same ▸ start))

def clear (blocked bytes : List K) : Bool :=
  bytes.all fun k => !blocked.contains k

theorem clear_iff (blocked bytes : List K) :
    clear blocked bytes = true ↔ ∀ k ∈ bytes, k ∉ blocked := by
  simp [clear, List.all_eq_true]

-- Additional blocked bytes or a longer access cannot repair an overlap.
theorem conflict (a b c d : List K) (h : clear a c = false) :
    clear (a ++ b) (c ++ d) = false := by
  simp [clear, List.all_eq_true, Bool.eq_false_iff] at *
  grind

def grant (blocked allowed bytes : List K) : Bool :=
  decide bytes.Nodup && clear blocked bytes && bytes.all allowed.contains

theorem grant_iff (blocked allowed bytes : List K) :
    grant blocked allowed bytes = true ↔
    bytes.Nodup ∧ ∀ k ∈ bytes, k ∈ allowed ∧ k ∉ blocked := by
  simp [grant, clear_iff, List.all_eq_true]
  grind

-- The two windows, stack and resume must all have disjoint byte identities.
def windows (site body stack : List K) (resume : K) :=
  decide (site ++ body ++ stack ++ [resume]).Nodup

theorem windows_iff (site body stack : List K) (resume : K) :
    windows site body stack resume = true ↔
      site.Nodup ∧ body.Nodup ∧ stack.Nodup ∧
      clear site body = true ∧ clear (site ++ body) stack = true ∧
      resume ∉ site ++ body ++ stack := by
  simp [windows, List.nodup_append, clear_iff]
  grind

-- Instruction indices may change. Equality of the emitted reference
-- sequence keeps the corresponding target, width, direction and predicate.
def ordered (xs ys : List P) : Bool := decide (xs = ys)

theorem ordered_iff (xs ys : List P) :
    ordered xs ys = true ↔ ∀ i : Nat, xs[i]? = ys[i]? := by
  simp only [ordered, decide_eq_true_eq]
  exact ⟨by rintro rfl i; rfl, fun eq => List.ext_getElem? eq⟩

end Replacement
