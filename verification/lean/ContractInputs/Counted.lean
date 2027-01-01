import AnalysisInputs.Common
import Proofs.Counted
import Proofs.Scan

namespace ContractInputs
open AnalysisInputs Counted

private def ops : List Op := [.load,.store,.advance,.dec,.fill,.nop,.other]

-- Compare both NZ encodings for every four-op body over this alphabet.
-- The extra op changes Z. No ordering constraint ties DEC to a data op.
private def bodies : IO Unit := do
  for copy in [false,true] do
    for absolute in [false,true] do
      for (a,i) in ops.zipIdx do
        for (b,j) in ops.zipIdx do
          for (c,k) in ops.zipIdx do
            for (d,l) in ops.zipIdx do
              row "counted" [flag copy, flag absolute, i,j,k,l]
                [flag (grammar copy [a,b,c,d])]

private def fills : IO Unit := do
  for b in [:256] do
    let n := iterations b
    for d in [0xc100,65535-n,65536-n,11] do
      for variant in [:6] do
        -- Valid JR or JP, wrong payload, length, condition, or re-entry.
        let ok := b != 0 && fits d n && disjoint 0 15 d n && variant < 2
        row "byte-fill" [b,d,variant] [flag ok]

private def copies : IO Unit := do
  for a in [1,2,127,255] do
    for b in [1,3,128,255] do
      let total := (reads 0 [a,b]).length
      for s in [0x5000,65535-total,65536-total] do
        let d := 0xc000
        let edges := if s == 0x5000 then [s-b,s-b+1,s+total-1,s+total,65535-b,65536-b] else []
        for e in [d+a-1,d+a] ++ edges do
          for size in [total-1,total,total+1] do
            let ok := size == total && fits s total && fits d a && fits e b &&
              disjoint s total d a && disjoint s total e b && disjoint d a e b
            row "copy-pair" [a,b,s,d,e,size] [flag ok]
  -- A branch into the second setup also bypasses the first source advance.
  for pc in [0,3,6,8,9,10,11,12,14,16,19,20,21,22,23,26] do
    row "copy-entry" [pc] [flag (!(0 < pc && pc < 26))]

-- Vary one group at a time. The three independent loads must establish
-- every role. The update is judged by its observable register transition.
def scans : IO Unit := do
  for i in [:3] do
    for j in [:3] do
      for k in [:3] do
        row "scan-setup" [i,j,k] [flag ([0,1,2].all fun r => [i,j,k].contains r)]
  let updates : List Scan.Op := [.pointer,.index,.remaining,.nop]
  for (a,i) in updates.zipIdx do
    for (b,j) in updates.zipIdx do
      for (c,k) in updates.zipIdx do
        row "scan-update" [i,j,k] [flag (Scan.accepts a b c)]

def counted : IO Unit := do
  bodies
  fills
  copies
  scans

end ContractInputs
