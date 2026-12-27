import AnalysisInputs.Common
import Proofs.Assignments
import Proofs.Compression
import Proofs.Mask

namespace AnalysisInputs

private def values (m : BitVec 8) :=
  (Mask.walk m m BitVec.and_self).map BitVec.toNat

-- ARM AND r1,r1,#x / AND r2,r2,#y / STRBNE r0,[r1,r2,LSL #1].
-- With r1 as the index, only assignments on the diagonal are possible.
private def products (budget a b : Nat) (same : Bool) : List Nat :=
  let pairs := Assignments.pairs (values (.ofNat 8 a)) (values (.ofNat 8 b)) same
  match Assignments.bounded budget pairs with
  | none => [0]
  | some xs =>
    let raw := (xs.map fun (x, y) => x + 2*y).mergeSort
    let sorted := Compression.starts raw
    let compress := match sorted with
      | x :: y :: _ => Compression.regular (y - x) sorted
      | _ => false
    -- Include both extreme starts, gaps and one byte above the full range.
    let probes := [0, 1, 2, 3, 4, 8, 0x80, a + 2 * (if same then a else b), 766]
    [raw.length, flag compress] ++ raw ++ probes.map (fun byte => flag (raw.contains byte))

def alternatives (budget : Nat) : IO Unit := do
  let masks := [0, 1, 2, 3, 5, 7, 8, 15, 31, 63, 0x55, 0x80, 0xaa, 0xfe, 0xff]
  for a in masks do
    for b in masks do
      for same in [false, true] do
        row "product" [a, b, flag same] (products budget a b same)

end AnalysisInputs
