import AnalysisInputs.Common
import Proofs.GuardedPaths

namespace AnalysisInputs.GuardedPaths
open _root_.GuardedPaths

-- CMP r0,#k followed by ADDNE r1,r1,#4 or STRNE r2,[r1],#4,
-- then LDR r3,[r1]. Compare the independent one-word read policies
-- and every possible word start. The post-index store uses old r1.
private def arm : IO Unit := do
  for base in [0, 0x02000000, 0xfffffff8] do
    for x in [some 0, some 1, some 0xffffffff, none] do
      for imm in [0,1] do
        let reads := bases x imm base
        let policies := [base, base + 4].map fun allowed => flag (reads.all (· == allowed))
        for store in [false,true] do
          let writes := stores x imm base store
          row "guardedBase" [base, flag x.isSome, x.getD 0, imm, flag store]
            (policies ++ [reads.length] ++ reads ++ writes)

-- Record both continuations even for a single reachable destination.
private def sh : IO Unit := do
  for t in [some false, some true, none] do
    for takeOn in [false,true] do
      for slot in [false,true] do
        row "guardedSlot" [t.map flag |>.getD 2, flag takeOn, flag slot]
          ([false,true].map (delivered t takeOn slot))

def cases : IO Unit := do
  arm
  sh

end AnalysisInputs.GuardedPaths
