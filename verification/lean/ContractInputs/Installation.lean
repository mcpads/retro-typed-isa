import AnalysisInputs.Common
import Proofs.Installation

namespace ContractInputs
open AnalysisInputs Installation

-- SH-2, big endian. The second RTS and its slot belong to a separate
-- uncalled definition. The supplied longword is never loaded.
private def body (pc : Nat) : List Byte :=
  [(pc,0), (pc+1,11), (pc+2,0), (pc+3,9)]

private def pool : List Byte :=
  [(0x3000,0), (0x3001,0x55), (0x3002,0xaa), (0x3003,0xff)]

private def position (i : Nat) := (5*i + 3) % 12

def installation : IO Unit := do
  let bodies := [body 0x1000, body 0x2000]
  let bytes := bodies.flatten ++ pool
  for i in [:12] do
    for j in [:14] do
      for change in [:2] do
        let locate : Lookup := fun a => do
          let k ← bytes.findIdx? (fun r => r.1 == a)
          if k != i then some (position k)
          else if j == 13 then none else some j
        let file : Lookup := fun offset => do
          let k ← (List.range 12).find? (fun n => position n == offset)
          let r ← bytes[k]?
          some (if k == i then (r.2 + change) % 256 else r.2)
        row "installed-calls" [i,j,change] [flag (installed locate file bodies pool)]

end ContractInputs
