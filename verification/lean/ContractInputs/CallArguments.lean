import AnalysisInputs.Common
import Proofs.CallArguments

namespace ContractInputs
open AnalysisInputs CallArguments

def callArguments : IO Unit := do
  -- The later push executes in the call slot. Addresses are measured
  -- from the pointer seen by the callee. Vary the declared area, not SP.
  for older in [0, 17, 127] do
    for newer in [0, 61] do
      let bytes := put (put (fun _ => none) 4 older) 0 newer
      for count in [0, 4, 8] do
        for off in [0, 1, 3, 4, 5, 8, 4294967292, 4294967295] do
          row "call-argument" [older, newer, count, off] (read bytes count off)

end ContractInputs
