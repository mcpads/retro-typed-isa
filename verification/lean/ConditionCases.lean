import Proofs
import AnalysisInputs.Common

open AnalysisInputs

-- Emit pairs in architectural register order. A missing pair is a
-- rejection. The receiver tries every pair, including the excluded ones.
private def psx : IO Unit := do
  let regs := List.finRange 32
  for s in regs do
    for f in regs do
      let mut pairs := #[]
      for a in regs do
        for b in regs do
          if Psx.Guard.accepts s f a b then
            pairs := pairs.push (32*a.val + b.val)
      row "psx-guard" [s.val, f.val] pairs.toList

def main : IO Unit := do
  psx
  for cc in List.finRange 15 do
    row "arm-mov" [cc.val] [Arm.Predicate.mask cc]
