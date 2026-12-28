import Proofs.WidthRuns
import AnalysisInputs.Common

namespace HookInputs
open AnalysisInputs

-- Mode 2*M+X, each bit set for an eight-bit register. Each REP/SEP
-- uses the old mode. The following immediate widths use its result.
private def block (mode stage : Nat) (set : Bool) : Nat × List (Nat × Nat) :=
  let mask := [2,1,3][stage]!
  let next := if set then mode ||| mask else mode &&& (3-mask)
  let op := if set then 0xe2 else 0xc2
  let a := [0xa9,0x11] ++ if next.testBit 1 then [] else [0x22]
  let x := [0xa2,0x33] ++ if next.testBit 0 then [] else [0x44]
  (next,[(mode,op),(mode,mask*16)] ++ (a ++ x).map (next,·))

private def routine (mode choices : Nat) : List (Nat × Nat) :=
  let a := block mode 0 (choices.testBit 0)
  let b := block a.1 1 (choices.testBit 1)
  let c := block b.1 2 (choices.testBit 2)
  a.2 ++ b.2 ++ c.2

def widths : IO Unit := do
  for mode in [:4] do
    for choices in [:8] do
      let pairs := routine mode choices
      let label := fun i => pairs[i]!.1
      let starts := (List.range pairs.length).filter fun i => i == 0 || label (i-1) != label i
      let runs := starts.zip (starts.drop 1 ++ [pairs.length])
      for available in [:pairs.length+1] do
        let fields := runs.flatMap fun (start,stop) =>
          [start,stop,label start, ((List.range available).filter fun i => start ≤ i && i < stop).length]
        row "width-runs" [mode,choices,available] ([pairs.length,runs.length] ++ pairs.map Prod.snd ++ fields)

end HookInputs
