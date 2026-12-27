import AnalysisInputs.Common
import Proofs.Calls

namespace AnalysisInputs
open Frame

-- Positive rows include peak depth, calls with local depths and exits.
-- Rejections distinguish the call, return and preservation obligations.
private def report (peak : Nat) (calls : List (Nat × Nat)) (exit : Nat) :=
  [1, peak, calls.length] ++ calls.flatMap (fun (i, d) => [i, d]) ++ [1, exit]

private def savedR : Slot := ⟨8, 4, by decide, by decide⟩
private def savedLR : Slot := ⟨4, 4, by decide, by decide⟩

private def armFrame (drop overwrite : Nat) (preserve restore link badAlign : Bool) :=
  let trace := [Event.releaseTo (8 - drop), .reserve]
  let dirty := match overwrite with
    | 1 => [Event.write savedR]
    | 2 => [Event.write savedLR]
    | _ => []
  -- Only one branch writes. Both paths pass through the call.
  let saved := fun s => common (replay s (some ()) (trace ++ [.call]))
    (replay s (some ()) (trace ++ dirty ++ [.call]))
  let r := if restore then saved savedR else across (some ()) [preserve]
  let lr := if link then saved savedLR else across none [true]
  if badAlign then [0, 1]
  else if lr.isNone then [0, 2]
  else if r.isNone then [0, 3]
  else report 8 [(5, 8)] 9

private def twoCalls (size : Nat) (save first second wrong : Bool) :=
  let depth := if save then size else 0
  let r := if save then (some ()) else across (some ()) [first, second]
  if wrong then [0, 1]
  else if r.isNone then [0, 3]
  else report (depth + size) [(1, depth), (2, depth)] 4

def calls : IO Unit := do
  let bs := [false, true]
  for drop in [0, 4, 8] do
    for overwrite in [:3] do
      for preserve in bs do
        for restore in bs do
          for lr in bs do
            for bad in bs do
              row "arm-frame" [drop, overwrite, flag preserve, flag restore, flag lr, flag bad]
                (armFrame drop overwrite preserve restore lr bad)
  for size in [2, 4] do
    for save in bs do
      for first in bs do
        for second in bs do
          for wrong in bs do
            row "summaries" [size, flag save, flag first, flag second, flag wrong]
              (twoCalls size save first second wrong)
  for mode in [:5] do
    let width := if mode == 2 || mode == 3 then 2 else 1
    for longCall in bs do
      for callee in bs do
        for longReturn in bs do
          for caller in bs do
            let expected := if longCall != callee then [0, 1]
              else if longReturn != caller then [0, 2]
              else report (width + if longCall then 3 else 2) [(1, width)] 3
            row "wdc-frame" [mode, flag longCall, flag callee, flag longReturn, flag caller] expected

end AnalysisInputs
