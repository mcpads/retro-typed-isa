import AnalysisInputs.Common
import Proofs.GuardedImage

namespace AnalysisInputs
open GuardedImage

-- CMP r0,#0 followed by SWPNE. Input 2 denotes an unknown r0.
-- The fourth byte either has a gap, names the last byte of a detached
-- instruction, or has an independent identity.
def guardedImage : IO Unit := do
  for source in [0:3] do
    let alternatives : List (List Access) :=
      if source == 0 then [] else [[⟨false,512,4⟩,⟨true,512,4⟩]]
    for rights in [0:4] do
      for tail in [0:4] do
        let m : Image := {
          logical := fun x => rights.testBit (if x.write then 1 else 0)
          mapping := fun a =>
            if a != 515 then some (1, a - 496)
            else match tail with
              | 0 => none
              | 1 => some (1,15)
              | 2 => some (2,15)
              | _ => some (1,19)
          fixed := fun k => k.1 == 1 && k.2 < 16 }
        let answer := if verify m alternatives then [0]
          else if !rights.testBit 0 then [1,0]
          else if !rights.testBit 1 then [1,1]
          else if tail == 0 then [2,515] else [3,515,387]
        row "guardedImage" [source, rights, tail] answer

end AnalysisInputs
