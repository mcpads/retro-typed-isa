import AnalysisInputs.Common
import Proofs.WordWrites

namespace ContractInputs
open AnalysisInputs WordWrites

namespace Tracked

-- A calls B twice. The first JAL slot can write V, and the JR slot
-- can write W. Neither the concrete external declaration nor a callback
-- promises the absence of intermediate stores. Only form 5 reaches C
-- from B. C writes T.
private def a := 0x100
private def b := 0x200
private def c := 0x300
private def w := 0x700
private def v := 0x704
private def t := 0x708

private def height (f : Nat) := if f == a then 2 else if f == b then 1 else 0

private def programs (form slots : Nat) : Program where
  graph f :=
    if f == a then
      let calls : List CallLimits.Site := [⟨0x108,8⟩, ⟨0x110,8⟩]
      if form == 3 then ⟨8, [], calls.map fun pc => (pc, .target b)⟩
      else ⟨8, calls.map fun pc => (pc,b), []⟩
    else if f == b && form == 4 then ⟨8, [], [(⟨0x218,8⟩, .word w)]⟩
    -- Two hops from A distinguish a store in a grandchild
    -- from an open obligation beyond its immediate callees.
    else if f == b && form == 5 then ⟨8, [(⟨0x208,8⟩, c)], []⟩
    else if f == b && form == 6 then ⟨8, [], [(⟨0x208,8⟩, .target 0x500)]⟩
    else ⟨0, [], []⟩
  defined := if form == 3 then [a,c] else [a,b,c]
  tracked := [w,v,t]
  stores :=
    -- Form 2 loads the original word, writes zero, then restores the
    -- saved value in the return slot. Both store PCs are obligations.
    (if slots.testBit 0 then [⟨a,0x10c,v⟩] else []) ++
    (if slots.testBit 1 then [⟨a,0x124,w⟩] else []) ++
    (if form == 1 || form == 2 then [⟨b,0x204,w⟩] else []) ++
    (if form == 2 then [⟨b,0x20c,w⟩] else []) ++ [⟨c,0x304,t⟩]

-- The executable model's path limit covers each possible internal call.
private theorem ranked (form slots : Nat) :
    CallLimits.Ranked (programs form slots).graph height := by
  intro f s h site
  by_cases atA : f = a
  · subst f
    by_cases outside : form = 3
    · simp [programs, outside] at site
    · simp [programs, outside] at site
      have eq : h = b := by grind only
      subst h
      decide
  · simp [programs, atA] at site
    split at site
    · contradiction
    split at site
    next edge =>
      have eq := edge.1
      have last := (Prod.mk.inj (List.mem_singleton.mp site)).2
      subst f h
      decide
    split at site <;> contradiction

-- The rows emitted for a closed root really list each required site
-- once, even when multiple legal chains reach its owner.
private theorem listed (form slots f : Nat)
    (ok : scope (programs form slots) height f = .closed) :
    Exact (programs form slots) f (reachable (programs form slots) height f) := by
  have order := ranked form slots
  apply reachable_exact order ((scope_iff order f).mp ok)
  simp only [programs]
  repeat' first | split | decide

private def fields (s : Store) := [s.owner, s.pc, s.word]

private def checked (m : Program) (f : Nat) : List Nat :=
  let sites := reachable m height f
  let queries := [[w], [v], [t], [0x70c], [w,v], [t,t]]
  let extra : Store := ⟨c,0x308,t⟩
  let accept := fun xs => flag (accepts m height f xs)
  let changes := match sites with
    | [] => [0,0,0]
    | s :: rest =>
      let replacement := {s with word := if s.word == w then v else w}
      [accept rest, accept (s :: sites), accept (replacement :: rest)]
  [1,sites.length] ++ sites.flatMap fields ++
    queries.map (fun q => flag (allows m height f q)) ++
    [accept sites, accept sites.reverse] ++ changes ++ [accept (extra :: sites)]

def report (form slots f : Nat) : List Nat :=
  let m := programs form slots
  match scope m height f with
  | .closed => checked m f
  | .unknown => 2 :: List.replicate 13 0
  | .external => 3 :: List.replicate 13 0
  | .callback => 4 :: List.replicate 13 0

end Tracked

def wordWrites : IO Unit := do
  for form in [:7] do
    for slots in [:4] do
      for f in [0x100,0x200,0x300,0x400] do
        row "word-writes" [form,slots,f] (Tracked.report form slots f)

end ContractInputs
