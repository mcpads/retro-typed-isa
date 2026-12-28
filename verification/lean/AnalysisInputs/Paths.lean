import Proofs.Paths
import AnalysisInputs.Common

namespace AnalysisInputs

def paths : IO Unit := do
  for a in [:24] do
    for b in [:24] do
      for flip in [false, true] do
        let states := Paths.arrivals a b flip
        row "path-input" [a,b,flag flip] (flag (!states.contains 3) :: states)
  for a in [:8] do
    for b in [:8] do
      for c in [:4] do
        let k := fun i => if i == 0 then a else if i == 1 then b else c
        let all := (List.range 3).all
        let reachable := Paths.fromEntry k
        let exits := Paths.canReturn k
        row "path-exit" [a,b,c]
          ([if !all reachable then 1 else if !all exits then 2 else 0] ++
          (List.range 3).map fun i => flag (reachable i) + 2 * flag (exits i))

end AnalysisInputs
