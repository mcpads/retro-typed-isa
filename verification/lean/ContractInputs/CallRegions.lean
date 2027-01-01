import AnalysisInputs.Common
import Proofs.CallRegions

namespace ContractInputs
open AnalysisInputs CallRegions

def callRegions : IO Unit := do
  for target in [none, some 32, some 40] do
    for original in [9, 48] do
      for bypass in [false, true] do
        -- Slot 1 writes the proposed target. Slot 2 destroys a good
        -- target. Slots 3 and 4 supply different values of the argument.
        for slot in [0, 1, 2, 3, 4] do
          let arg := if slot == 3 then 9 else if slot == 4 then 49 else original
          for (tag, p) in [(0, Promise.volatile), (1, .keep), (2, .give 9)] do
            for write in [none, some 9] do
              let ans := if target == some 32 && valid p write then
                1 :: (exact p arg original bypass).toList
              else [0]
              row "call-region" [target.getD 0, original, flag bypass, slot, tag,
                flag write.isSome] ans

end ContractInputs
