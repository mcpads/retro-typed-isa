import AnalysisInputs.Common
import Proofs.ThumbCertificate
import Proofs.Scratch

namespace AnalysisInputs
open Arm.Predicate Arm.Guard ThumbCertificate GraphCertificates

-- Fixed CMP and MUL prefix. Widening a register at the branch also
-- requires widening it at the store on any possible fallthrough.
private def proposal (v5 : Bool) (x change : Nat) : List (Row Key) :=
  let actual := inputs v5 x
  let selected := match change with
    | 1 => actual.drop 1
    | 6 => inputs false x
    | 7 => actual.map (fun (f : Flags) => nzcv (f.val.testBit 3) (f.val.testBit 2) (f.val.testBit 1) true)
    | _ => actual
  let exactValue := some [if change == 2 then x ^^^ 1 else x]
  let branch := if change == 4 || change == 5 then none else exactValue
  let store := if change == 5 || change == 8 then none else exactValue
  let fall := selected.filter fun f => !(taken 2 f)
  (selected.map (fun f => claim false f branch)) ++
    (if change == 3 then [] else fall.map (fun f => claim true f store))

def thumbClaims : IO Unit := do
  for v5 in [false,true] do
    for (a,b) in [(65536,65536),(3,7),(1,0x80000000)] do
      for grant in [false,true] do
        for change in [:9] do
          let word := a*b % 2^32
          row "thumbClaims" [flag v5,a,b,flag grant,change]
            [flag (verify (rules v5 grant word) (proposal v5 word change))]

-- Original code: BCS/BEQ to one of two arms. A path leaves r1
-- untouched, replaces it, or increments it (read before write).
-- Its last data instruction always sets N and Z. Location 1 is r1,
-- 2 is Z and 3 is N. The proposed MOVS r1,#1 writes all three.
private def useGraph (z outside : Bool) (left right l : Nat) : Flow.Graph where
  successors
    | 0 => [1,3]
    | 1 => [2]
    | 2 | 3 => [4]
    | _ => []
  seed
    | 0 => z && l == 2
    | 1 => l == 1 && left == 2
    | 3 => l == 1 && right == 2
    | 4 => l == 1 && outside
    | _ => false
  kill
    | 1 => l != 1 || left != 0
    | 3 => l != 1 || right != 0
    | _ => false

def scratchSites : IO Unit := do
  for z in [false,true] do
    for outside in [false,true] do
      for left in [:3] do
        for right in [:3] do
          for allow in [:4] do
            let outputs := ([1,2] : List Nat).filter fun l => allow.testBit (l-1)
            let ok := Scratch.accepted (useGraph z outside left right)
              (List.range 5) 0 outputs [1,2,3]
            row "thumbScratch" [flag z,flag outside,left,right,allow] [flag ok]

end AnalysisInputs
