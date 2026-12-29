import Proofs.BranchLayout
import AnalysisInputs.Common

namespace AssemblyInputs
open BranchLayout AnalysisInputs

private def form (n : Nat) : Size :=
  match n % 3 with
  | 0 => .short
  | 1 => .long
  | _ => .auto

-- A:BNE B:BSR NOP*gap C:BRA NOP NOP D:NOP
private def layout (shape gap sizes : Nat) : Program :=
  let c := 2 + gap
  let d := c + 3
  { sites := [0,1,c]
    size := fun i => form (if i == 0 then sizes else if i == 1 then sizes / 3 else sizes / 9)
    target := fun i => match shape with
      | 0 => if i == 0 then c else if i == 1 then d else 0
      | 1 => if i == 0 then 1 else if i == 1 then c else 1
      | _ => if i == 0 then d else if i == 1 then 0 else c
    extensions := fun _ => 0
    count := d + 1
    capacity := 2^24 }

private def emit (p : Program) (x : Plan) (i : Nat) : List Nat :=
  if i ∈ p.sites then
    let op := if i == 0 then 0x66 else if i == 1 then 0x61 else 0x60
    let d := (BitVec.ofInt 16 (delta p x i)).toNat
    if wide p x i then [op,0,d/256,d%256] else [op,d%256]
  else [0x4e,0x71]

def branchLayout : IO Unit := do
  for shape in [:3] do
    for gap in [0,1,58,59,60,61,62,63,64] do
      for sizes in [:27] do
        let p := layout shape gap sizes
        let x := solve p
        row "m68k-branches" [shape,gap,sizes] <|
          if Legal p x then
            [1,offset p x 1,offset p x (gap+2),offset p x (gap+5)] ++
              (List.range p.count).flatMap (emit p x)
          else [0]

end AssemblyInputs
