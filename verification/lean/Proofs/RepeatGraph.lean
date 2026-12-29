import Proofs.Repeat

/-! Define reachability between whole instruction boundaries directly
using concrete stopping comparisons. A repeat of length n has n data
steps and one continuation. A separate caller's loop may re-enter it. -/
namespace RepeatGraph
open Repeat

variable {State : Type}
structure Program (State : Type) where
  ordinary : State → State → Prop
  repeatAt : State → Prop
  limit : State → Nat
  positive : ∀ s, repeatAt s → 0 < limit s
  search : State → Bool
  resume : State → Nat → State
  permitted : State → Nat → Prop

inductive Arrives (p : Program State) (entry : State → Prop) : State → Prop
  | start {s} (h : entry s) : Arrives p entry s
  | edge {s t} (seen : Arrives p entry s) (edge : p.ordinary s t) : Arrives p entry t
  | finish {s data n} (seen : Arrives p entry s) (atBlock : p.repeatAt s)
      (stopped : ends (p.search s) (p.limit s) data n) :
      Arrives p entry (p.resume s n)

def legal (p : Program State) (s : State) (n : Nat) : Prop :=
  (if p.search s then 1 else p.limit s) ≤ n ∧ n ≤ p.limit s

-- "contains" is the concretization of register assignments at graph
-- nodes. At a widening it may admit states which have no witness.
structure Closed (p : Program State) (entry contains : State → Prop) : Prop where
  seed : ∀ s, entry s → contains s
  next : ∀ s t, contains s → p.ordinary s t → contains t
  block : ∀ s n, contains s → p.repeatAt s → legal p s n → contains (p.resume s n)

theorem covers {p : Program State} {entry contains : State → Prop}
    (closed : Closed p entry contains) {s} (seen : Arrives p entry s) : contains s := by
  induction seen with
  | start h => exact closed.seed _ h
  | edge _ e ih => exact closed.next _ _ ih e
  | @finish s data n _ atBlock stop ih =>
    obtain ⟨lo, _, hi⟩ := (possible_length _ _ _).mp ⟨data, stop⟩
    exact closed.block s n ih atBlock ⟨lo, hi⟩

-- Conversely, all permitted prefixes are required by the unabstracted
-- path model. A single fixed completion is insufficient for CPIR/CPDR.
theorem exact_closure (p : Program State) (entry : State → Prop) :
    Closed p entry (Arrives p entry) := by
  refine ⟨fun _ h => .start h, fun _ _ a e => .edge a e, ?_⟩
  intro s n seen block legalLength
  obtain ⟨lo, hi⟩ := legalLength
  have positive := p.positive s block
  have pos : 0 < n := by split at lo <;> omega
  obtain ⟨data, stop⟩ := (possible_length _ _ _).mpr ⟨lo, pos, hi⟩
  exact .finish seen block stop

theorem permissions_cover {p : Program State} {entry contains : State → Prop}
    (closed : Closed p entry contains)
    (checked : ∀ s, contains s → p.repeatAt s → ∀ i, i < p.limit s → p.permitted s i)
    {s data n} (seen : Arrives p entry s) (block : p.repeatAt s)
    (stop : ends (p.search s) (p.limit s) data n) :
    ∀ i, i < n → p.permitted s i :=
  (permissions _ (p.positive s block) _).mpr (checked _ (covers closed seen) block) data n stop

def allows (x : Option Nat) (v : Nat) : Prop := ∀ w, x = some w → w = v

def agree (x y : Option Nat) : Option Nat := if x = y then x else none

theorem widening_keeps {x y v} (h : allows x v ∨ allows y v) :
    allows (agree x y) v := by
  unfold agree
  split
  · grind [allows]
  · simp [allows]

-- Every possible exit of a long search is covered by an unknown
-- projection. This says nothing about the values on an individual run.
theorem unknown_keeps (project : Nat → Nat) (n : Nat) :
    allows none (project n) := by simp [allows]

end RepeatGraph
