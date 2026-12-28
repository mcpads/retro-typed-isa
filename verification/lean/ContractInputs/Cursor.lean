import AnalysisInputs.Common
import Proofs.Cursor

namespace ContractInputs
open AnalysisInputs

-- ADDIU from zero, then a store with signed displacement on each visit.
-- The BNE slot advances the pointer even on the final (exiting) edge.
def cursors : IO Unit := do
  for count in [2,3,16,63,64,65,255] do
    for width in [1,2,4] do
      for stride in [width,4*width,12*width] do
        for start in [0,0x4000,0x4000+32764,2^32-256] do
          let extent := Cursor.required count stride width
          let mid := min extent (2^32-1-start)
          for room in [mid-1,mid,mid+1] do
            row "cursor" [count,width,stride,start,room] [flag (decide (extent ≤ room))]

-- No relation, inconsistent stride, unknown initial pointer, incorrect
-- bound register, reset on the back edge, invalid or aliased declaration.
def lostCursors : IO Unit := do
  for variant in [:8] do
    for stride in [(4 : Nat),8,12] do
      let declared := if variant == 2 then stride+4 else stride
      let p := if variant == 5 then stride else 0x4000+stride
      let same := Cursor.origin 0x4000 0 declared == Cursor.origin p 1 declared
      let evidence := [0,2,5].contains variant
      row "cursor-evidence" [variant,stride] [flag (evidence && same)]

end ContractInputs
