import AnalysisInputs.Common
import Proofs.Interfaces

namespace ContractInputs
open AnalysisInputs Interfaces

-- Three local definitions, one available external entry and one
-- undeclared target. Each concrete body also reserves its own local area.
private def targets : Nat → List Nat
  | 0 => []
  | 6 => [1,1]
  | 7 => [2,3]
  | n => [n-1]

private def report (a b c : Nat) : List Nat :=
  let locals := [0,1,2]
  let calls := fun i => targets ([a,b,c][i]?.getD 0)
  let edges := fun i => (calls i).zipIdx.map fun (j,k) => (j, 8*(i+1+k))
  let g : Graph := {
    edges
    peak := fun i => if i < 3 then 8*(i+1) + (if (calls i).length == 2 then 8 else 0) else 0
    assumed := fun j => j == 3
  }
  if locals.any (fun i => (calls i).contains 4) || !locals.all (g.cleared 3) then [0]
  else 1 :: locals.flatMap fun i =>
    let visits := g.visits 3 i
    let reachable := (List.range 4).filter (fun j => visits.any (·.1 == j))
    [g.peak i, Graph.maximum visits, flag (g.bound visits).isSome, reachable.length] ++
      reachable ++ [(edges i).length] ++ (edges i).flatMap (fun e => [e.1,e.2])

private def intervals : List Interval :=
  [⟨0,0,by decide⟩, ⟨0,1,by decide⟩, ⟨1,2,by decide⟩, ⟨0,2,by decide⟩, ⟨2,2,by decide⟩]

def interfaces : IO Unit := do
  for a in [:8] do
    for b in [:8] do
      for c in [:8] do
        row "dependency" [a,b,c] (report a b c)
  -- A foreign call returns inside 'have'. A second call increments the
  -- full 'need' interval. The caller promises the shifted 'want' interval.
  for (haveRange,i) in intervals.zipIdx do
    for (need,j) in intervals.zipIdx do
      for (want,k) in intervals.zipIdx do
        for saved in [false,true] do
          for args in [0,8] do
            let ok := covers need haveRange && covers want need && saved && args ≤ 4
            row "interface" [i,j,k,flag saved,args] [flag ok]

end ContractInputs
