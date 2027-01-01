import AnalysisInputs.Common
import Proofs.LeafAccess

namespace ContractInputs
open AnalysisInputs CallStorage LeafAccess

-- One longword push, a six-byte absolute move, the pop and RTS.
-- The map is a function on individual bytes, independent of windows.
def leafAccess : IO Unit := do
  let fixed := up 0x1000 12 ++ down 0x8000 4 ++ up 0x8000 4
  let aliases := [0x0fff,0x1000,0x100b,0x100c,
    0x2fff,0x3000,0x3001,0x3002,0x3003,0x3004,
    0x7ffb,0x7ffc,0x7fff,0x8000,0x8003,0x8004]
  let keys := aliases.map (fun x => some (0,x)) ++ [none, some (1,0x8000)]
  for write in [false,true] do
    let forbidden := fixed ++ if write then up 0x3000 4 else []
    for width in [1,2,4] do
      for lane in [:width] do
        for (key,i) in keys.zipIdx do
          let m : Mapping := fun a =>
            if a == (0x5000 + lane : Nat) then key else some (0,a.toNat)
          row "leaf-access" [flag write,width,lane,i]
            [flag (checkBytes m 0x5000 width forbidden)]

end ContractInputs
