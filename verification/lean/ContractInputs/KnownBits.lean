import AnalysisInputs.Common
import Proofs.KnownBits

namespace ContractInputs
open AnalysisInputs KnownBits

def knownBits : IO Unit := do
  let masks := [0, 1, 14, 48, 255, 2147483648, 4294967295]
  for a in [0, 48, 85, 127, 4294967295] do
    for b in [0, 1, 49, 85] do
      for keep in [false, true] do
        for m in masks do
          let before := answer m a [b]
          let after := if keep then before else answer m 0 [4294967295]
          row "known-call" [a, b, flag keep, m]
            [flag before.isSome, before.getD 0, flag after.isSome, after.getD 0]
  for (lo,hi) in [(0,0), (0,2), (48,49), (3,16),
                  (2147483646,2147483649), (4294967293,4294967295)] do
    for m in masks do
      row "known-range" [lo,hi,m] (answer m lo (List.range' (lo+1) (hi-lo))).toList

end ContractInputs
