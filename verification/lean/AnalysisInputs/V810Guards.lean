import AnalysisInputs.Common
import Proofs.V810Guards

namespace AnalysisInputs.V810Guards
open _root_.V810Guards

private def observe (op a b state : Nat) : IO Unit := do
  for imm in List.range 32 do
    let cc := imm % 16
    let taken := FlagTests.v810 cc state
    row "v810-branch" [op,a,b,imm]
      [2^state,setf imm state,2^state,flag taken,flag (!taken),
       flag (store cc state (· < 3)),flag (store cc state (fun _ => true))]

def cases : IO Unit := do
  for raw in List.range 16 do
    observe 0x1c raw 0 (psw raw)
  let h : Nat := 2^31
  for (a,b) in [(0,0),(1,0),(0,1),(h,0),(h,h-1),(h-1,h),(0,2*h-1),(2*h-1,1)] do
    observe 3 a b (Comparison.status h a b)
  for (a,b) in [(0,16),(h,15),(h-1,31),(2*h-1,31)] do
    let word := if b < 16 then b else 2*h + b - 32
    observe 0x13 a b (Comparison.status h a word)

end AnalysisInputs.V810Guards
