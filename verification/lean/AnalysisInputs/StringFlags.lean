import AnalysisInputs.Common
import Proofs.StringFlags

namespace AnalysisInputs.StringFlags
open _root_.StringFlags

private def direction (result : Option Bool) := (result.map flag).getD 2

-- CLD and REPE SCASB or CMPSW start at DI=0200h. With at most
-- three elements the ascending offset stays inside this seven-byte
-- window. Every comparison read is granted. Only MOV [DI],AL writes.
private def observe (wide : Bool) (cx : Nat) (stc z c : Bool) : List Nat :=
  let offsets := ((lengthsAtStore cx stc z c).map
    (fun n => 0x200 + n * SegmentStrings.width wide)).eraseDups.mergeSort
  let window := List.range' 0x200 7
  [flag (!offsets.isEmpty), offsets.length] ++ offsets ++
    [1, flag offsets.isEmpty] ++
    window.map (fun di => flag (offsets.all (· != di))) ++
    window.map (fun di => flag (offsets.all (· == di))) ++
    [direction (firstJump cx stc z), direction (nextJump cx stc z c)]

-- FC F3 op [F9] jZ 04 jC 02 88 05. Both taken arms exit the graph.
def cases : IO Unit := do
  for profile in [0, 1] do
    for op in [0xae, 0xa7] do
      for cx in [0, 1, 3] do
        for stc in [false, true] do
          for jz in [0x75, 0x74] do
            for jc in [0x73, 0x72] do
              row "stringFlag" [profile, op, cx, flag stc, jz, jc]
                (observe (op == 0xa7) cx stc (jz == 0x75) (jc == 0x73))

end AnalysisInputs.StringFlags
