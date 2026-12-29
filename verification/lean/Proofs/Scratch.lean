import Proofs.Liveness

/-! Every possible write by an insertion is either authorized by the
caller or invisible to all continuations. The graph associated with each
location counts overlapping reads, opaque exits and external demand as
uses. Only a definite replacement of the same storage kills demand. -/
namespace Scratch
open Flow
variable {L : Type} [DecidableEq L]

def accepted (graph : L → Graph) (nodes : List Nat) (site : Nat)
    (outputs writes : List L) : Bool :=
  writes.all fun x => decide (x ∈ outputs) || !(graph x).iterate nodes.length site

theorem agrees (graph : L → Graph) (nodes : List Nat)
    (bounded : ∀ l, (graph l).supported nodes)
    (site : Nat) (outputs writes : List L) :
    accepted graph nodes site outputs writes ↔
      ∀ l ∈ writes, l ∉ outputs → ¬(graph l).Live site := by
  simp only [accepted,List.all_eq_true,Bool.or_eq_true,decide_eq_true_eq,
    Bool.not_eq_true',Bool.eq_false_iff]
  have exactLive := fun l => (graph l).finite nodes (bounded l) site
  constructor
  · intro ok l written extra live
    exact (ok l written).resolve_left extra ((exactLive l).mpr live)
  · intro safe l written
    by_cases out : l ∈ outputs
    · exact Or.inl out
    · exact Or.inr fun reached => safe l written out ((exactLive l).mp reached)

-- An observation can be a read on just one arm, or after arbitrarily
-- many backedges. State it as a path independent of the fixed point.
inductive Reaches (g : Graph) : Nat → Nat → Prop where
  | here (i) : Reaches g i i
  | next (i j k) : j ∈ g.successors i → ¬g.kill i → Reaches g j k → Reaches g i k

theorem observable (g : Graph) {i j : Nat} (path : Reaches g i j) (seen : g.seed j) :
    g.Live i := by
  induction path with
  | here => exact .localUse _ seen
  | next i j _ edge keep _ ih => exact .through i j keep edge (ih seen)

theorem preserves (graph : L → Graph) (nodes : List Nat)
    (bounded : ∀ l, (graph l).supported nodes)
    {i j : Nat} {outputs writes : List L}
    (ok : accepted graph nodes i outputs writes)
    {l : L} (extra : l ∉ outputs) (path : Reaches (graph l) i j)
    (read : (graph l).seed j) : l ∉ writes :=
  fun written => (agrees graph nodes bounded i outputs writes).mp ok l written extra
    (observable _ path read)

end Scratch
