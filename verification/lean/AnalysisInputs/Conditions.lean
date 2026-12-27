import AnalysisInputs.Common
import Proofs.PartialFlags

namespace AnalysisInputs
open PartialFlags

private def answers (state mask : Nat) : List Nat :=
  let ask (f : Predicate.Test) :=
    -- PartialFlags.fully_known permits the direct evaluation for full inputs.
    if mask == 15 then flag (f state)
    else match query f mask state with
      | none => 2
      | some b => flag b
  ((List.range 16).map (fun cc => ask (motorola cc))) ++
    ((List.range 8).map (fun cc => ask (zilog cc)))

def conditions : IO Unit := do
  let table := ((List.range 16).map fun x => answers x 15).toArray
  for a in [:256] do
    for b in [:256] do
      let bits := subtract 128 a b
      have ok : bits < table.size := by
        simpa [table] using bounded 128 a b
      row "compare8" [a, b] table[bits]
  -- Include both extremes of signed and unsigned order on either side
  -- of the comparison, independently hiding every nonempty set of flags.
  for a in [0, 1, 127, 128, 255] do
    for b in [0, 1, 127, 128, 255] do
      for mask in [:15] do
        row "partial8" [a,b,mask] (answers (subtract 128 a b) mask)

end AnalysisInputs
