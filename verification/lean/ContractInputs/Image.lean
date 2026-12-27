import AnalysisInputs.Common
import Proofs.Image
import Proofs.Installation

namespace ContractInputs
open AnalysisInputs Image

-- Each of the two producers can be absent or own one or two bytes.
-- Equal claims still require two owners and therefore conflict.
private def writer (code : Nat) : Claims :=
  if code == 0 then [] else
  let start := (code-1)/2
  let count := (code-1)%2 + 1
  (List.range count).map fun j => (start+j, 0xa0+start+j)

private def plan (before after guard left right : Nat) : List Nat :=
  let input := (List.range before).map (0x10 + ·)
  let xs := writer left ++ writer right
  let owned := xs.map Prod.fst
  if guard == 1 && (before < 2 || after < 2 || owned.contains 1) then [0]
  else if admitted input after xs then 1 :: build input after xs
  else if ¬owned.Nodup ∨ ∃ i ∈ owned, i ≥ after then [0]
  else match (List.range after).find? (fun i => i ≥ before && !owned.contains i) with
    | some i => [2,i]
    | none => [0]

-- Place a three-byte Z80 JP immediately after a retained header. Compare
-- each instruction byte with its own required position, not just the PC.
private def jump (target variant : Nat) : List Nat :=
  let bytes := [0xc3, target%256, target/256]
  let claims := bytes.zipIdx.map fun (v,i) => (0x8000+i,v)
  let layout : Installation.Lookup := fun pc =>
    let i := pc-0x8000
    if variant == i+1 then none
    else if variant == i+4 then some (i+2)
    else some (i+1)
  let slots : Installation.Lookup := fun j => if 1 ≤ j ∧ j ≤ 3 then bytes[j-1]? else none
  if !(Installation.scan layout slots [] claims) then [0]
  else 1 :: 0x40 :: bytes ++ [0x55]

def images : IO Unit := do
  for before in [0,4,6] do
    for after in [:8] do
      for guard in [:2] do
        for left in [:15] do
          for right in [:15] do
            row "image" [before,after,guard,left,right] (plan before after guard left right)
  for target in [0,0xff,0x100,0x1234,0x8000,0xffff] do
    for variant in [:7] do
      row "pinned" [target,variant] (jump target variant)

end ContractInputs
