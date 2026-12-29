import AnalysisInputs.Common
import Proofs.EntryChecks
namespace AnalysisInputs
open EntryChecks

-- Compare ordered failures first, then single-use approvals. Replies
-- 0 pass, 1 permission failures, 2 exit mismatch.
private def verdict (bad need given : List Nat) : List Nat :=
  if !bad.isEmpty then 1 :: bad
  else if exactExits need given then [0] else [2]

def entryChecks : IO Unit := do
  for second in [1,2,3] do
    for reads in [1,3] do
      for writes in [1,2,3,4] do
        for exits in [0:3] do
          let bad := failed (copy reads writes) [2,second]
          let given := if exits == 0 then [1,0] else if exits == 1 then [0] else [0,1,1]
          row "copyEntries" [second,reads,writes,exits] (verdict bad [0,1] given)
  for a in [0,1,2] do
    for mask in [0:4] do
      -- 2 means A unknown. Only definitely nonzero A skips the store.
      let bad := if a == 1 then [] else [1]
      let needed := [6,32]
      let given := needed.filter fun pc => mask.testBit (if pc == 6 then 0 else 1)
      row "guardedEntries" [a,mask] (verdict bad needed given)
end AnalysisInputs
