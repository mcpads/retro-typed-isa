import AnalysisInputs.Common
import Proofs.Flow

namespace AnalysisInputs
open Flow

private def actions : List Use :=
  [.independent, .access, .merge .left false, .merge .right false, .merge .left true,
   .merge .right true, .access]

private def loads : List Load := [.word, .left, .right]

def flow : IO Unit := do
  for target in [0, 2, 3, 4] do
    for likely in [false, true] do
      for flags in [:64] do
        for outside in [false, true] do
          let g := branch target flags likely outside
          -- Also test stationarity in the executable model.
          let fixed := branchLive target flags likely outside
          for i in [:5] do
            unless fixed i == g.step fixed i do throw (IO.userError "non-stationary liveness")
          let bits := (List.range 4).flatMap fun i =>
            flag (fixed i) :: (List.range 5).map (fun j => flag ((g.successors i).contains j))
          row "live" [target, flag likely, flags, flag outside] bits
  for (a, i) in loads.zipIdx do
    for (u, j) in actions.zipIdx do
      for (v, k) in actions.zipIdx do
        row "slot-load" [i, j, k] [flag (allReady [a] [u, v])]
      for (b, k) in loads.zipIdx do
        row "load-join" [i, j, k] [flag (allReady [a, b] [u])]
  for site in [1, 3] do
    for k in [:4] do
      let pending := (loads[k]?).toList
      row "pending-exit" [site, k] [flag (allReady pending [.boundary])]

end AnalysisInputs
