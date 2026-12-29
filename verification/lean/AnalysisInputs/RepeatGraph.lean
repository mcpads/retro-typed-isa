import AnalysisInputs.Common
import Proofs.RepeatGraph

namespace AnalysisInputs
open Repeat

-- Set HL=DE. Follow a copy with LD (DE),A, or a search with LD (HL),A.
-- The first write of the copy occurs before any increment. A search
-- performs no writes until its successor, after at least one comparison.
def repeatGraph : IO Unit := do
  for op in [0xedb0, 0xedb8, 0xedb1, 0xedb9] do
    let motion := if op == 0xedb0 || op == 0xedb1 then Motion.up else Motion.down
    let search := op == 0xedb1 || op == 0xedb9
    for start in ([0, 0xff, 0xffff] : List Nat) do
      for n in [1, 2, 4] do
        let steps := if search then (List.range n).map (· + 1) else List.range (n + 1)
        let written := steps.map fun i => (walk start 65536 motion i).toNat
        let probes := (List.range 9).map fun i =>
          flag (!written.contains ((start + 65536 - 4 + i) % 65536))
        let remainingCounts := if search then List.range n else [0]
        row "repeatZ80" [op, start, n] (probes ++ remainingCounts)

  -- The continuation of MVN/MVP sees the full C, X, Y and DBR.
  -- The byte-index case includes a second lap with B nonzero.
  for op in [0x54, 0x44] do
    let motion := if op == 0x54 then Motion.up else Motion.down
    for ring in ([256, 65536] : List Nat) do
      for c in [0, 1, 256] do
        let follow (x : Nat) := (walk x ring motion (c + 1)).toNat
        row "repeatWdc" [op, ring, c] [65535, follow (ring - 1), follow 0, 0x34]

end AnalysisInputs
