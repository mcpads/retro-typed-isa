import AnalysisInputs.Common
import Proofs.CallCertificates

namespace AnalysisInputs
open CallCertificates

-- Two live chains from the same parent. Use a real finite type so
-- [false,true] contains the entire inventory.
def callCertificates : IO Unit := do
  let sites : Bool → List (Site Bool) := fun f =>
    if f then [] else [⟨true,2,2⟩,⟨true,0,2⟩]
  for root in [4,6,8,10,12] do
    for child in [2,4,6] do
      for height in [0,1,9] do
        let peak := fun f : Bool => if f then child else root
        let rank := fun f : Bool => if f then 0 else height
        let ok := [false,true].all (validAt peak rank sites (fun _ => 4))
        row "callClaims" [root,child,height] [flag ok]
end AnalysisInputs
