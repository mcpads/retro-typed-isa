import Proofs.Liveness

/-! Finite paths from an entry and to an approved exit use opposite
orientations of the same graph. A path to an exit is existential, even
at a branch. Infinite executions can still exist. -/
namespace Paths

abbrev Edges := Nat → List Nat

def graph (n : Nat) (edges : Edges) (seed : Nat → Bool) : Flow.Graph where
  successors i := if i < n then edges i else []
  seed i := i < n && seed i
  kill _ := false

def reach (n : Nat) (edges : Edges) (seed : Nat → Bool) :=
  (graph n edges seed).iterate n

inductive Reaches (n : Nat) (edges : Edges) (seed : Nat → Bool) : Nat → Prop where
  | here (i) : i < n → seed i → Reaches n edges seed i
  | step (i j) : i < n → j ∈ edges i → Reaches n edges seed j → Reaches n edges seed i

theorem exact_reach (n : Nat) (edges : Edges) (seed : Nat → Bool) (i : Nat) :
    reach n edges seed i ↔ Reaches n edges seed i := by
  have h := (graph n edges seed).finite (List.range n) (by
    intro j out
    simp only [List.mem_range] at out
    simp [graph,out]) i
  rw [List.length_range] at h
  refine h.trans ⟨fun live => ?_, fun path => ?_⟩
  · clear h
    induction live with
    | localUse i atSeed =>
      simp [graph] at atSeed
      exact .here _ atSeed.1 atSeed.2
    | through i j _ edge _ ih =>
      by_cases mem : i < n
      · exact .step i j mem (by simpa [graph,mem] using edge) ih
      · simp [graph,mem] at edge
  · clear h
    induction path with
    | here i mem yes => exact .localUse _ (by simp [graph, mem, yes])
    | step i j mem edge _ ih =>
      exact .through i j (by simp [graph]) (by simpa [graph,mem] using edge) ih

def reverse (n : Nat) (edges : Edges) (j : Nat) :=
  (List.range n).filter (fun i => j ∈ edges i)

theorem reverse_edge (n : Nat) (edges : Edges) (i j : Nat) :
    i ∈ reverse n edges j ↔ i < n ∧ j ∈ edges i := by simp [reverse]

-- The oracle for the two-vertex Rust check follows from unrestricted
-- finite paths. Either start at an exit or step to the other vertex.
theorem two_vertices (edges : Edges) (exit : Nat → Bool) (i j : Nat)
    (hi : i < 2) (hj : j < 2) (ne : i ≠ j) :
    Reaches 2 edges exit i ↔ exit i ∨ (exit j ∧ i ∈ reverse 2 edges j) := by
  rw [← exact_reach]
  simp [reach, graph, Flow.Graph.iterate, Flow.Graph.step, hi, reverse_edge]
  constructor
  · rintro (yes | ⟨k,edge,hk,yes⟩)
    · exact .inl yes
    · rcases (show k = i ∨ k = j by omega) with rfl | rfl
      · exact .inl yes
      · exact .inr ⟨yes,edge⟩
  · rintro (yes | ⟨yes,edge⟩)
    · exact .inl yes
    · exact .inr ⟨j,edge,hj,yes⟩

-- Two conditional blocks followed by a return. Each block has a
-- concrete Boolean state. Execute the slot on the taken arm and on
-- ordinary fallthrough. The optional edge operation flips a bit on
-- backedges, including a jump to the branch itself.
def slot (op : Nat) (b : Bool) : Bool :=
  match op with
  | 0 => b
  | 1 => false
  | 2 => true
  | _ => !b

def pair (i : Nat) (b : Bool) := 2*i + if b then 1 else 0

def arms (a b : Nat) (flip : Bool) (v : Nat) : List Nat :=
  let i := v / 2
  let bit := v % 2 == 1
  let k := if i == 0 then a else b
  let target := k % 3
  let after := slot (k/6) bit
  if i < 2 then
    [pair target (if flip && target ≤ i then !after else after),
     pair (i+1) (if k/3%2 == 1 then bit else after)]
  else []

def arrivals (a b : Nat) (flip : Bool) :=
  let pred := reverse 6 (arms a b flip)
  let seen := reach 6 pred (· == 0)
  (List.range 3).map fun i =>
    (if seen (pair i false) then 1 else 0) + (if seen (pair i true) then 2 else 0)

-- Return, unconditional jump to 0..2, conditional branch to 0..2,
-- or a summarized external call. The last block has no fallthrough.
def destinations (k : Nat → Nat) (i : Nat) : List Nat :=
  match k i with
  | 0 => []
  | 1 | 2 | 3 => [k i - 1]
  | 7 => [i+1]
  | _ => [k i - 4, i+1]

def fromEntry (k : Nat → Nat) :=
  reach 3 (reverse 3 (destinations k)) (· == 0)

def canReturn (k : Nat → Nat) :=
  reach 3 (destinations k) (fun i => k i == 0)

-- An exit and a loop at the same branch are allowed. A reachable
-- self-loop with no onward path is a distinct case.
example : canReturn (fun i => if i == 0 then 4 else 0) 0 = true := by decide
example : canReturn (fun i => if i == 0 then 6 else if i == 2 then 3 else 0) 0 = true ∧
    canReturn (fun i => if i == 0 then 6 else if i == 2 then 3 else 0) 2 = false := by decide

end Paths
