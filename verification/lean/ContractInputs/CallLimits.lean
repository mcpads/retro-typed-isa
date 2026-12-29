import AnalysisInputs.Common
import Proofs.CallLimits

namespace ContractInputs
open AnalysisInputs CallLimits

-- Three PSX definitions. At A and at direct calls in B, the second JAL
-- slot increases the suspended depth from 8 to 16. B also reaches 24
-- bytes locally, including when there are no calls. C is disconnected.
private def bodyA := 0x1000
private def bodyB := 0x2000
private def bodyC := 0x3000
private def entryX := 0x4000
private def entryY := 0x5000
private def cell := 0x6000

private def program (form entry : Nat) : Body :=
  if entry = bodyA then
    ⟨16, [(⟨0x100c,8⟩,bodyB),(⟨0x1014,16⟩,bodyB)], []⟩
  else if entry = bodyB then
    ⟨24, [], match form with
    | 1 => [(⟨0x200c,8⟩,.target entryX),(⟨0x2014,16⟩,.target entryX)]
    | 2 => [(⟨0x2018,8⟩,.word cell),(⟨0x2034,16⟩,.word cell)]
    | _ => []⟩
  else ⟨4, [], [(⟨0x3008,4⟩,.target entryY)]⟩

private def height (entry : Nat) := if entry == bodyA then 1 else 0

-- Enumerating all the way to the leaves takes just one internal edge.
private theorem finite (form : Nat) : Ranked (program form) height := by
  intro entry site callee edge
  unfold program at edge
  split at edge
  · subst entry
    simp only [List.mem_cons, Prod.mk.injEq, List.not_mem_nil, or_false] at edge
    rcases edge with ⟨_,rfl⟩ | ⟨_,rfl⟩ <;> decide
  · split at edge <;> contradiction

-- Use the declarations of this fixture, without consulting the computed
-- path inventory. A concrete target gets one budget even when called twice.
private def requests (form f extra alteration : Nat) : Budgets :=
  let x := (Key.external entryX, extra)
  let y := (Key.external entryY, extra)
  let first := (Key.callback bodyB 0x2018 cell, extra)
  let second := (Key.callback bodyB 0x2034 cell, 0)
  let known := if f == bodyC then [y] else match form with
    | 1 => [x]
    | 2 => [first,second]
    | _ => []
  match alteration with
  | 1 => if known.isEmpty then [x] else known.drop 1
  | 2 => (known.head?.getD x) :: known
  | 3 => (if f == bodyC then x else y) :: known
  | 4 => [(.callback bodyB 0x2018 (cell + 4), extra), second]
  | 5 => [first, (first.1,0)]
  | 6 => [(.callback bodyA 0x2018 cell, extra), second]
  -- Keep both identities and move the allowance to the deeper site.
  | 7 => [(first.1,0), (second.1,extra)]
  | _ => known

-- The certificate omits, reduces, inflates or adds an entry. In the
-- two-definition case alter the child while leaving the root intact.
private def proposals (g : Program) (b : Budgets) (f : Nat) : List Nat :=
  let last := if f == bodyC then bodyC else bodyB
  let n := peak g height b last
  let rest := if f == bodyA then [(bodyA,peak g height b bodyA)] else []
  let intact := (last,n) :: rest
  let test := fun t => flag (verify g height b f t)
  [test intact, test rest, test ((last,n-1) :: rest), test ((last,n+1) :: rest),
   test ((entryX,0) :: intact), n]

private def result (form f extra limit alteration : Nat) : List Nat :=
  let g := program form
  let b := requests form f extra alteration
  match check g height b f limit with
  | .invalid => [0]
  | .overflow => [2]
  | .exceeded n => [3,n]
  | .accepted n =>
    -- An attaining path is mandatory, ties are allowed. The Rust
    -- receiver independently checks each reported site and sums its cost.
    let path := (paths g (height f) f).find? fun p => cost g b p == n
    [1,n, (path.map (cost g b)).getD (2^32)] ++ proposals g b f

def callLimits : IO Unit := do
  for form in [:3] do
    for (f,root) in [bodyA,bodyB,bodyC].zipIdx do
      for extra in [0,8,32,4294967280] do
        for limit in [39,40,80,4294967295] do
          let variants := if form == 2 && f != bodyC then 8 else 4
          for alteration in [:variants] do
            row "call-limit" [form,root,extra,limit,alteration] (result form f extra limit alteration)

end ContractInputs
