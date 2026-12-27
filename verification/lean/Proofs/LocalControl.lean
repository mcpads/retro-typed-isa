/-! Checked assembly, reference/assembly.md. The CPU supplies a mapping to
a byte offset, possibly absent. Address equality still includes the bank,
segment or other architectural coordinates. No inference from label names. -/
namespace LocalControl

inductive Verdict where
  | entry | reject | external
  deriving DecidableEq, Repr

structure Span (α : Type) where
  first : Nat
  bytes : Nat
  address : α

variable {α : Type} [DecidableEq α]

def classify (code : List (Span α)) (labels : List α) (size : Nat)
    (offset : Option Nat) (target : α) : Verdict :=
  match offset with
  | some k =>
    if k < size then
      if code.any (fun s => s.first == k && s.address == target) then .entry else .reject
    else if target ∈ labels then .reject else .external
  | none => if target ∈ labels then .reject else .external

theorem entry_iff (code : List (Span α)) (names : List α) (size : Nat)
    (offset : Option Nat) (target : α) :
    classify code names size offset target = .entry ↔
      ∃ s ∈ code, offset = some s.first ∧ s.first < size ∧ s.address = target := by
  cases offset <;> simp [classify, List.any_eq_true] <;> (repeat' split) <;> grind

theorem outside_iff (code : List (Span α)) (names : List α) (size : Nat)
    (offset : Option Nat) (target : α) :
    classify code names size offset target = .external ↔
      (∀ k, offset = some k → size ≤ k) ∧ target ∉ names := by
  cases offset <;> simp [classify] <;> (repeat' split) <;> grind

theorem named_end (code : List (Span α)) (names : List α) (size : Nat)
    (target : α) (h : target ∈ names) :
    classify code names size (some size) target = .reject := by
  simp [classify, h]

theorem aliases (code : List (Span α)) (names others : List α)
    (size k : Nat) (target : α) (h : k < size) :
    classify code names size (some k) target = classify code others size (some k) target := by
  simp [classify, h]

-- Nonzero disjoint declarations give a unique destination, even without
-- assuming architectural addresses are consecutive integers.
def separated (code : List (Span α)) :=
  code.Pairwise (fun a b => a.first < b.first ∧ a.first + a.bytes ≤ b.first)

omit [DecidableEq α] in
theorem unique (code : List (Span α)) (h : separated code)
    (i j : Nat) (hi : i < code.length) (hj : j < code.length)
    (same : code[i].first = code[j].first) : i = j := by
  have sorted := List.pairwise_iff_getElem.mp h
  rcases Nat.lt_trichotomy i j with lt | eq | gt
  · exact (Nat.ne_of_lt (sorted i j hi hj lt).1 same).elim
  · exact eq
  · exact (Nat.ne_of_lt (sorted j i hj hi gt).1 same.symm).elim

theorem no_interior (code : List (Span α)) (h : separated code) (names : List α)
    (size k i : Nat) (hi : i < code.length) (target : α)
    (lo : code[i].first < k) (up : k < code[i].first + code[i].bytes)
    (inside : k < size) : classify code names size (some k) target = .reject := by
  have sorted := List.pairwise_iff_getElem.mp h
  have no : ∀ s ∈ code, s.first ≠ k := by
    intro s hs
    obtain ⟨j, hj, rfl⟩ := List.getElem_of_mem hs
    rcases Nat.lt_trichotomy i j with lt | eq | gt
    · have gap := (sorted i j hi hj lt).2
      omega
    · subst j; omega
    · have prev := (sorted j i hj hi gt).1
      omega
  simp [classify, inside, List.any_eq_true]
  grind

end LocalControl
