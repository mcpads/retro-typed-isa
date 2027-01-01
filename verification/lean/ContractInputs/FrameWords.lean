import AnalysisInputs.Common
import Proofs.FrameWords

namespace ContractInputs
open AnalysisInputs FrameWords

def frameWords : IO Unit := do
  -- Pairs of (live SP, operand base), both relative to entry SP.
  -- Include a stale pointer below SP and a misaligned one.
  let layouts : List (Int × Int) :=
    [(-4,-4), (-4,-4), (-36,-32), (-36,-36), (-4,-3), (-4,-8), (-60,-60)]
  for ((sp,base),layout) in layouts.zipIdx do
    for args in [0,4,8] do
      for field in [:16] do
        for store in [false,true] do
          let (ok,saved) := report sp (Int.ofNat args) (first base field) store
          row "frame-word" [layout,args,field,flag store] [flag ok,flag saved]

end ContractInputs
