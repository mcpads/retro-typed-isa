import Proofs.VfpuViews
import AnalysisInputs.Common

namespace EffectInputs
open AnalysisInputs VfpuViews

def vfpu : IO Unit := do
  for d in [:128] do
    row "quad-order" [d] ((List.range 4).map (cell d))
    let other := 4 * ((bank d + 1) % 8)
    for s in [:128] do
      -- Two-input products isolate conflicts against the left, right
      -- and both sources. Neither case prohibits source-source sharing.
      row "quad-repeat" [d,s,other]
        [flag (overlap d s), flag (sine d s),
         flag (quaternion d s other), flag (quaternion d other s),
         flag (quaternion d s s), flag (homogeneous d other s)]

end EffectInputs
