import AnalysisInputs.Common
import Proofs.CountedBranches

namespace AnalysisInputs
open CountedBranches

-- Each CP has a conditional absolute jump over an unpermitted store.
-- cc 0..3 uses the common NZ,Z,NC,C order in the two instruction sets.
def countedBranches : IO Unit := do
  for a in [0,1,127,128,255] do
    for b in [0,128] do
      for cpu in [0:2] do
        for cc in [0:(if cpu == 0 then 8 else 4)] do
          let jump := PartialFlags.zilog cc (PartialFlags.subtract 128 (Int.ofNat a) (Int.ofNat b))
          row "cpJump" [a,b,cpu,cc] [flag jump, flag (!jump), flag jump, flag jump]
  for b in [0,1,2,255] do
    let (jump, value) := djnz b
    row "djnz" [b] [flag jump,flag (!jump),flag jump,value]
  for cc in [6,7] do
    for imm in [0,1] do
      for lo in [0,1,65535] do
        let old := 0x12340000 + lo
        let (jump, value) := dbcc (if cc == 7 then imm == 0 else imm != 0) old
        row "dbcc" [cc,imm,old] [flag jump,flag (!jump),flag jump,value]

end AnalysisInputs
