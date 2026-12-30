import AnalysisInputs.Common
import Proofs.SegmentImage

namespace AnalysisInputs.SegmentImage
open _root_.SegmentImage CallStorage

-- For each A3 store, place a single written byte on a chosen code
-- byte, a detached NOP, protected data, a hole, fresh storage, or
-- a different device with the same offset as the first instruction.
private def assigned (n : Nat) : List (Option Key) :=
  (List.range n).map (fun i => some (0,i)) ++
    [some (0,0x80),some (0,0x90),none,some (0,0xa0),some (1,0)]

private def mapByte (lane : Nat) (dest : Option Key) (a : Int) : Option Key :=
  if a = 0x8000 + 0x40 + lane then dest
  else if a = 0x5000 then some (0,0x90)
  else if a ≥ 0x8000 then some (0,a.toNat)
  else some (0,a.toNat - 0x4100)

def cases : IO Unit := do
  for width in [2,4] do
    let len := width + 1
    let fixed := up (0x4000+0x100) len ++ [0x4000+0x180,0x5000]
    let writes := up (0x8000+0x40) width
    for lane in List.range width do
      for dest in assigned len do
        let key := dest.getD (0,0)
        row "i386-image" [8*width,lane,flag dest.isSome,key.1,key.2]
          [flag (allowed (mapByte lane dest) writes fixed)]

end AnalysisInputs.SegmentImage
