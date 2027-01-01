import AnalysisInputs.Common
import Proofs.Installation
import Proofs.LinearOutput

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

  -- The independent file includes a two-byte header and two holes.
  -- Search positions by addition. Code is in reverse address order.
  for start in [0x1000, 0xfffffff4] do
    let claims : List Byte := [(start+4,0),(start+5,9),(start,0),(start+1,11),
      (start+8,0),(start+9,0x55),(start+10,0xaa),(start+11,0xff)]
    let snapshot : List Nat := [9,7,0,11,1,2,0,9,3,4,0,0x55,0xaa,0xff]
    for skip in [0,1,2,3,7] do
      for count in [0,4,10,11,12,13,14] do
        for change in [:15] do
          let altered := snapshot.zipIdx.map fun (v,i) =>
            if i == change then (v+1)%256 else v
          let base := start - 2 + skip
          let file := (altered.drop skip).take count
          let ok := claims.all fun r => file.zipIdx.any fun (v,i) =>
            base + i == r.1 && v == r.2
          row "linear-output" [start,skip,count,change] [flag ok]

end ContractInputs
